//! Brigadier's `StringReader` with its errors, and the suggestions the
//! parser meets on the way (`CommandDispatcher.getCompletionSuggestions`).

use glam::{DVec3, IVec3};

/// A syntax error (`CommandSyntaxException`) with the cursor it names.
#[derive(Clone, Debug, PartialEq)]
pub struct SyntaxError {
    pub message: String,
    pub at: usize,
}

pub type Parse<T> = Result<T, SyntaxError>;

/// `Commands.performPrefixedCommand`'s two lines for a syntax error: the
/// message, then the ten characters before the cursor and the rest.
pub fn error_lines(input: &str, e: &SyntaxError) -> Vec<String> {
    let at = e.at.min(input.len());
    let start = input[..at].char_indices().rev().nth(9).map_or(0, |(i, _)| i);
    let dots = if start > 0 { "..." } else { "" };
    vec![e.message.clone(), format!("{dots}{}<--[HERE]", &input[start..])]
}

pub struct Reader<'a> {
    pub text: &'a str,
    pub at: usize,
    /// Online players' names, which selectors suggest and old forms check.
    pub players: &'a [String],
    /// Where the suggestions start and the words that fit what is typed.
    pub suggestions: Option<(usize, Vec<String>)>,
    /// Root of the innermost command being completed, including after
    /// `execute … run` and `return run`.
    pub(super) command_start: usize,
    /// v1.6: how many commands deep the parse is (`execute … run`, `return
    /// run`), so a long nested line can't exhaust the stack.
    pub depth: u32,
    /// v1.7 Track 6: ids the world has (functions, stopwatches), for
    /// suggestions; `None` offers none.
    pub known: Option<&'a super::Known>,
    /// v1.13 Track 6: whether nobody asks for the suggestions. Going through
    /// every block's id for them takes longer than setting one.
    quiet: bool,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str, players: &'a [String]) -> Self {
        Self { text, at: 0, players, suggestions: None, command_start: 0, depth: 0, known: None, quiet: false }
    }

    /// A reader of text no player is typing: it makes no suggestions.
    pub fn quiet(text: &'a str) -> Self {
        Self::quiet_among(text, &[])
    }

    /// The same where `players` are online.
    pub fn quiet_among(text: &'a str, players: &'a [String]) -> Self {
        Self { quiet: true, ..Self::new(text, players) }
    }

    /// Whether words offered from `start` could be suggested, for a caller
    /// that has to put the list together first: a long line would make it
    /// once for each of its arguments.
    pub fn offers(&self, start: usize) -> bool {
        !self.quiet && !self.text[start.min(self.text.len())..].contains(char::is_whitespace)
    }

    pub fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub fn done(&self) -> bool {
        self.at >= self.text.len()
    }

    pub fn skip(&mut self) {
        self.at += self.peek().map_or(0, char::len_utf8);
    }

    pub fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.skip();
        }
        found
    }

    pub fn eat_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.skip();
        }
    }

    pub fn error<T>(&self, message: impl Into<String>) -> Parse<T> {
        self.error_at(self.at, message)
    }

    pub fn error_at<T>(&self, at: usize, message: impl Into<String>) -> Parse<T> {
        Err(SyntaxError { message: message.into(), at })
    }

    /// `argument.…`: what is missing at the end of the input.
    pub fn incomplete<T>(&self) -> Parse<T> {
        self.error("Unknown or incomplete command. See below for error")
    }

    /// Whether the word being typed could still become a longer one.
    pub fn completing(&self) -> bool {
        self.suggestions.as_ref().is_some_and(|(at, words)| {
            let typed = self.text[*at..].trim_start_matches("minecraft:");
            !typed.is_empty() && words.iter().any(|w| w.len() > typed.len())
        })
    }

    /// Offers `words` for what is typed from `start` to the end, when the
    /// end is still inside this argument.
    pub fn suggest<S: AsRef<str>>(&mut self, start: usize, words: impl IntoIterator<Item = S>) {
        if !self.offers(start) {
            return;
        }
        let typed = &self.text[start.min(self.text.len())..];
        // Some registries supply bare paths, others fully qualified ids.
        // Preserve an explicit namespace exactly once in the input.
        let path = typed.strip_prefix("minecraft:");
        let prefix = path.unwrap_or(typed);
        let start = start + typed.len() - prefix.len();
        let matches = |s: &str| s.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix));
        let fits = words.into_iter().filter_map(|w| {
            let word = w.as_ref();
            let bare = word.strip_prefix("minecraft:").unwrap_or(word);
            if path.is_some() {
                (!bare.contains(':') && matches(bare)).then(|| bare.to_owned())
            } else {
                (matches(word) || matches(bare)).then(|| word.to_owned())
            }
        });
        let fits: Vec<String> = fits.take(4096).collect();
        match &mut self.suggestions {
            Some((at, list)) if *at == start => list.extend(fits),
            Some((at, _)) if *at > start => {}
            s => *s = Some((start, fits)),
        }
    }

    /// The space between two arguments, with something after it or not.
    pub fn space(&mut self) -> Parse<()> {
        if self.done() {
            return self.incomplete();
        }
        if !self.eat(' ') {
            return self.error("Expected whitespace to end one argument, but found trailing data");
        }
        Ok(())
    }

    /// Whether another argument follows (and steps to it).
    pub fn more(&mut self) -> Parse<bool> {
        if self.done() {
            return Ok(false);
        }
        self.space()?;
        Ok(true)
    }

    /// Runs `f`, going back to where it started when it fails.
    pub fn attempt<T>(&mut self, f: impl FnOnce(&mut Self) -> Parse<T>) -> Parse<T> {
        let start = self.at;
        let out = f(self);
        if out.is_err() {
            self.at = start;
        }
        out
    }

    /// The next word, up to a space.
    pub fn token(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// One of the literal words that can follow here.
    pub fn literal(&mut self, words: &[&'static str]) -> Parse<&'static str> {
        self.literal_with_hidden(words, &[])
    }

    /// Recognize branches that have their own errors, but only suggest
    /// the ones the game has implemented.
    pub(super) fn literal_with_hidden(
        &mut self,
        words: &[&'static str],
        hidden: &[&'static str],
    ) -> Parse<&'static str> {
        // A namespace can qualify a resource id, never a literal.
        if !self.rest().starts_with("minecraft:") {
            self.suggest(self.at, words);
        }
        let start = self.at;
        let token = self.token();
        match words.iter().chain(hidden).find(|w| **w == token) {
            Some(w) => Ok(w),
            None if token.is_empty() => self.incomplete(),
            None => {
                self.at = start;
                self.error("Incorrect argument for command")
            }
        }
    }

    /// `readUnquotedString`: letters, digits, `_`, `-`, `.` and `+`.
    pub fn unquoted(&mut self) -> &'a str {
        let rest = self.rest();
        let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+');
        let end = rest.find(|c| !ok(c)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// `readString`: quoted with either quote, or unquoted.
    pub fn string(&mut self) -> Parse<String> {
        let Some(quote) = self.peek().filter(|c| matches!(c, '"' | '\'')) else {
            return Ok(self.unquoted().to_string());
        };
        self.skip();
        let mut out = String::new();
        let mut escaped = false;
        while let Some(c) = self.peek() {
            self.skip();
            if escaped {
                if c != quote && c != '\\' {
                    return self.error(format!("Invalid escape sequence '{c}' in quoted string"));
                }
                out.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == quote {
                return Ok(out);
            } else {
                out.push(c);
            }
        }
        self.error("Unclosed quoted string")
    }

    /// An identifier's path (`ResourceLocation.read`), other namespaces kept.
    pub fn id(&mut self) -> Parse<&'a str> {
        let start = self.at;
        let rest = self.rest();
        let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/' | ':');
        let end = rest.find(|c| !ok(c)).unwrap_or(rest.len());
        let id = &rest[..end];
        if id.is_empty() {
            return if self.done() { self.incomplete() } else { self.error("Invalid ID") };
        }
        if id.matches(':').count() > 1 {
            return self.error_at(start, "Invalid ID");
        }
        self.at += end;
        Ok(id.strip_prefix("minecraft:").unwrap_or(id))
    }

    fn numeral(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-'))).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    pub fn int(&mut self, min: i32, max: i32) -> Parse<i32> {
        let start = self.at;
        let text = self.numeral();
        if text.is_empty() {
            return if self.done() { self.incomplete() } else { self.error("Expected integer") };
        }
        let Ok(n) = text.parse::<i32>() else {
            return self.error_at(start, format!("Invalid integer '{text}'"));
        };
        if n < min {
            return self.error_at(start, format!("Integer must not be less than {min}: found {n}"));
        }
        if n > max {
            return self.error_at(start, format!("Integer must not be more than {max}: found {n}"));
        }
        Ok(n)
    }

    pub fn double(&mut self) -> Parse<f64> {
        let start = self.at;
        let text = self.numeral();
        if text.is_empty() {
            return if self.done() { self.incomplete() } else { self.error("Expected double") };
        }
        match text.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(n),
            _ => self.error_at(start, format!("Invalid double '{text}'")),
        }
    }

    pub fn float(&mut self, min: f32, max: f32) -> Parse<f32> {
        let start = self.at;
        let text = self.numeral();
        if text.is_empty() {
            return if self.done() { self.incomplete() } else { self.error("Expected float") };
        }
        let Some(n) = text.parse::<f32>().ok().filter(|n| n.is_finite()) else {
            return self.error_at(start, format!("Invalid float '{text}'"));
        };
        if n < min {
            return self.error_at(start, format!("Float must not be less than {}: found {}", jf(min), jf(n)));
        }
        if n > max {
            return self.error_at(start, format!("Float must not be more than {}: found {}", jf(max), jf(n)));
        }
        Ok(n)
    }

    pub fn bool(&mut self) -> Parse<bool> {
        self.suggest(self.at, ["false", "true"]);
        let start = self.at;
        match self.unquoted() {
            "true" => Ok(true),
            "false" => Ok(false),
            "" => self.error("Expected boolean"),
            other => self.error_at(start, format!("Invalid boolean: expected 'true' or 'false' but found '{other}'")),
        }
    }

    /// `TimeArgument`: a number and a unit, at least `min` ticks and (v1.9
    /// Track 7: Java 26.4's bound, read as a double) at most 2147483647.
    pub fn time(&mut self, min: i32) -> Parse<i32> {
        let start = self.at;
        let value = self.double()?;
        let unit = match self.unquoted() {
            "d" => 24_000.0,
            "s" => 20.0,
            "t" | "" => 1.0,
            _ => return self.error_at(start, "Invalid unit"),
        };
        let ticks = (value * unit + 0.5).floor() as i64;
        if ticks < i64::from(min) {
            return self.error_at(start, format!("The tick count must not be less than {min}: found {ticks}"));
        }
        if ticks > i64::from(i32::MAX) {
            let max = i32::MAX;
            return self.error_at(start, format!("The tick count must not be greater than {max}: found {ticks}"));
        }
        Ok(ticks as i32)
    }
}

/// Java's `Float.toString` for the sizes commands print (`5.0`, `0.5`).
pub fn jf(n: f32) -> String {
    if n.fract() == 0.0 && n.abs() < 1.0e7 { format!("{n:.1}") } else { format!("{n}") }
}

/// Where a command runs: Java's `CommandSourceStack` position and rotation.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub pos: DVec3,
    /// Yaw and pitch, Java degrees.
    pub rotation: [f64; 2],
    /// The anchor's height over `pos` (`EntityAnchorArgument.Anchor.apply`).
    pub anchor: f64,
}

/// One coordinate: absolute, or an offset from the source (`~`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Coordinate {
    pub relative: bool,
    pub value: f64,
}

impl Coordinate {
    pub fn get(self, origin: f64) -> f64 {
        if self.relative { origin + self.value } else { self.value }
    }
}

/// Java's `Coordinates`: world coordinates, or `^left ^up ^forwards`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Position {
    World([Coordinate; 3]),
    Local(DVec3),
}

/// `~ ~ ~`.
pub const HERE: Position = Position::World([Coordinate { relative: true, value: 0.0 }; 3]);

impl Position {
    /// `Vec3Argument` (`centre`: a whole absolute x or z gains 0.5) or
    /// `BlockPosArgument` (`block`: absolute coordinates are whole).
    pub fn parse(r: &mut Reader, centre: bool, block: bool) -> Parse<Self> {
        r.suggest(r.at, ["~", "^"]);
        let start = r.at;
        if r.done() {
            return r.error("Incomplete (expected 3 coordinates)");
        }
        let local = r.peek() == Some('^');
        let mut out = [Coordinate { relative: false, value: 0.0 }; 3];
        for (i, slot) in out.iter_mut().enumerate() {
            if i > 0 {
                if !r.eat(' ') {
                    return r.error_at(start, "Incomplete (expected 3 coordinates)");
                }
                r.suggest(r.at, [if local { "^" } else { "~" }]);
            }
            *slot = if local { Self::local_part(r, start)? } else { Self::world_part(r, centre && i != 1, block)? };
        }
        if local {
            return Ok(Self::Local(DVec3::new(out[0].value, out[1].value, out[2].value)));
        }
        Ok(Self::World(out))
    }

    fn local_part(r: &mut Reader, start: usize) -> Parse<Coordinate> {
        if r.done() {
            return r.error("Expected a coordinate");
        }
        if !r.eat('^') {
            return r.error_at(start, "Cannot mix world and local coordinates (everything must either use ^ or not)");
        }
        let blank = r.peek().is_none_or(char::is_whitespace);
        Ok(Coordinate { relative: true, value: if blank { 0.0 } else { r.double()? } })
    }

    pub fn world_part(r: &mut Reader, centre: bool, block: bool) -> Parse<Coordinate> {
        if r.peek() == Some('^') {
            return r.error("Cannot mix world and local coordinates (everything must either use ^ or not)");
        }
        if r.done() {
            return r.error(if block { "Expected a block position" } else { "Expected a coordinate" });
        }
        let relative = r.eat('~');
        if relative && r.peek().is_none_or(char::is_whitespace) {
            return Ok(Coordinate { relative, value: 0.0 });
        }
        if block && !relative {
            return Ok(Coordinate { relative, value: f64::from(r.int(i32::MIN, i32::MAX)?) });
        }
        let start = r.at;
        let mut value = r.double()?;
        if centre && !relative && !r.text[start..r.at].contains('.') {
            value += 0.5;
        }
        Ok(Coordinate { relative, value })
    }

    /// `Coordinates.getPosition`.
    pub fn resolve(self, at: &At) -> DVec3 {
        match self {
            Self::World([x, y, z]) => DVec3::new(x.get(at.pos.x), y.get(at.pos.y), z.get(at.pos.z)),
            Self::Local(d) => {
                // `LocalCoordinates.getPosition`, from the anchor.
                let [yaw, pitch] = at.rotation;
                let (yc, ys) = ((yaw + 90.0).to_radians().cos(), (yaw + 90.0).to_radians().sin());
                let (xc, xs) = ((-pitch).to_radians().cos(), (-pitch).to_radians().sin());
                let (xcu, xsu) = ((-pitch + 90.0).to_radians().cos(), (-pitch + 90.0).to_radians().sin());
                let forwards = DVec3::new(yc * xc, xs, ys * xc);
                let up = DVec3::new(yc * xcu, xsu, ys * xcu);
                let left = -forwards.cross(up);
                at.pos + DVec3::Y * at.anchor + forwards * d.z + up * d.y + left * d.x
            }
        }
    }

    pub fn block(self, at: &At) -> IVec3 {
        self.resolve(at).floor().as_ivec3()
    }
}

/// v1.9 Track 7: Java 26.4's two-coordinate arguments (`ColumnPosArgument`
/// and `Vec2Argument` through `Coordinates.parseXZ`), which take local
/// `^left ^forwards` coordinates too (26.3 refused `^`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pos2 {
    World([Coordinate; 2]),
    /// Left and forwards.
    Local([f64; 2]),
}

impl Pos2 {
    /// `centre` and `block` as in [`Position::parse`].
    pub fn parse(r: &mut Reader, centre: bool, block: bool) -> Parse<Self> {
        r.suggest(r.at, ["~", "^"]);
        let start = r.at;
        if r.done() {
            return r.error("Incomplete (expected 2 coordinates)");
        }
        if r.peek() == Some('^') {
            // `LocalCoordinates.parseXZ`.
            let left = Position::local_part(r, start)?;
            if !r.eat(' ') {
                return r.error_at(start, "Incomplete (expected 2 coordinates)");
            }
            r.suggest(r.at, ["^"]);
            let forwards = Position::local_part(r, start)?;
            return Ok(Self::Local([left.value, forwards.value]));
        }
        let x = Position::world_part(r, centre, block)?;
        if !r.eat(' ') {
            return r.error_at(start, "Incomplete (expected 2 coordinates)");
        }
        r.suggest(r.at, ["~"]);
        Ok(Self::World([x, Position::world_part(r, centre, block)?]))
    }

    /// `Coordinates.getPosition`'s x and z from a source at `pos` facing
    /// `yaw` (`LocalCoordinates.XZ.apply`: the yaw alone, through `Mth`'s
    /// float sine table).
    pub fn resolve(self, pos: DVec3, yaw: f64) -> [f64; 2] {
        match self {
            Self::World([x, z]) => [x.get(pos.x), z.get(pos.z)],
            Self::Local([left, forwards]) => {
                let angle = f64::from((yaw as f32 + 90.0) * (std::f64::consts::PI / 180.0) as f32);
                let (cos, sin) =
                    (f64::from(crate::knockback::mth_cos(angle)), f64::from(crate::knockback::mth_sin(angle)));
                // forwards (cos, 0, sin); left = -(forwards x up) = (sin, 0, -cos).
                [pos.x + cos * forwards + sin * left, pos.z + sin * forwards - cos * left]
            }
        }
    }
}

/// `RotationArgument`: yaw then pitch, `~` from the source's.
pub type Rotation = [Coordinate; 2];

pub fn rotation(r: &mut Reader) -> Parse<Rotation> {
    r.suggest(r.at, ["~"]);
    let start = r.at;
    if r.done() {
        return r.error("Incomplete (expected 2 coordinates)");
    }
    let yaw = Position::world_part(r, false, false)?;
    if !r.eat(' ') {
        return r.error_at(start, "Incomplete (expected 2 coordinates)");
    }
    Ok([yaw, Position::world_part(r, false, false)?])
}

pub fn resolve_rotation([yaw, pitch]: Rotation, at: &At) -> [f64; 2] {
    [yaw.get(at.rotation[0]), pitch.get(at.rotation[1])]
}

/// A range (`MinMaxBounds`): either end may be missing.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Range {
    pub fn parse(r: &mut Reader, whole: bool) -> Parse<Self> {
        let start = r.at;
        let number = |r: &mut Reader| -> Parse<Option<f64>> {
            let (from, rest) = (r.at, r.rest());
            // A `..` ends the number (`isAllowedInputChar`).
            let bytes = rest.as_bytes();
            let end = (0..bytes.len())
                .find(|&i| match bytes[i] {
                    b'0'..=b'9' | b'-' => false,
                    b'.' => bytes.get(i + 1) == Some(&b'.'),
                    _ => true,
                })
                .unwrap_or(bytes.len());
            r.at += end;
            let text = &rest[..end];
            if text.is_empty() {
                return Ok(None);
            }
            if whole {
                return match text.parse::<i32>() {
                    Ok(n) => Ok(Some(f64::from(n))),
                    Err(_) if text.contains('.') => r.error_at(from, "Only whole numbers are allowed; not decimals"),
                    Err(_) => r.error_at(from, format!("Invalid integer '{text}'")),
                };
            }
            match text.parse::<f64>() {
                Ok(n) => Ok(Some(n)),
                Err(_) => r.error_at(from, format!("Invalid double '{text}'")),
            }
        };
        if r.done() {
            return r.error("Expected value or range of values");
        }
        let min = number(r)?;
        let max = if r.rest().starts_with("..") {
            r.at += 2;
            number(r)?
        } else {
            min
        };
        if min.is_none() && max.is_none() {
            return r.error_at(start, "Expected value or range of values");
        }
        if let (Some(a), Some(b)) = (min, max)
            && a > b
        {
            return r.error_at(start, "Min cannot be bigger than max");
        }
        Ok(Self { min, max })
    }

    pub fn has(self, v: f64) -> bool {
        self.min.is_none_or(|m| v >= m) && self.max.is_none_or(|m| v <= m)
    }
}
