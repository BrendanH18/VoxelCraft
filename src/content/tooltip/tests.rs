//! The expected lines are what Java 26.4.1's `ItemStack.getTooltipLines`
//! puts together from its item defaults (`Item.Properties`, the data
//! generator's `items.json`) and en_us.json.

use super::*;
use crate::enchant::{Enchantment, Enchants};
use crate::item::{ArmorMaterial, ArmorPiece, Tier, ToolKind};
use crate::potion::Potion;

const PLAYER: Viewer = Viewer { creative: false, advanced: false, bases: Some([1.0, 4.0]), map: None, peaceful: false };
const CREATIVE: Viewer = Viewer { creative: true, ..PLAYER };

fn shown(stack: &Stack, viewer: &Viewer) -> Vec<(String, u32)> {
    lines(stack, viewer).iter().map(|l| (l.text.words().into_owned(), l.colour)).collect()
}

/// The stack `/give` makes of `text`.
fn given(text: &str) -> Stack {
    crate::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn check(stack: &Stack, viewer: &Viewer, expected: &[(&str, u32)]) {
    let expected: Vec<(String, u32)> = expected.iter().map(|(t, c)| ((*t).to_owned(), *c)).collect();
    assert_eq!(shown(stack, viewer), expected, "{:?}", stack.item);
}

#[test]
fn weapons_show_the_players_damage_and_speed_in_green() {
    let main = ("When in Main Hand:", GRAY);
    // `ToolMaterial.DIAMOND` 3 + the sword's 3 + the player's 1; 4 - 2.4.
    let sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1);
    check(&sword, &PLAYER, &[("", GRAY), main, (" 7 Attack Damage", DARK_GREEN), (" 1.6 Attack Speed", DARK_GREEN)]);
    let axe = Stack::new(Item::tool(ToolKind::Axe, Tier::Wood), 1);
    check(&axe, &PLAYER, &[("", GRAY), main, (" 7 Attack Damage", DARK_GREEN), (" 0.8 Attack Speed", DARK_GREEN)]);
    // A wooden hoe adds nothing to the damage, and the line is still there.
    let hoe = Stack::new(Item::tool(ToolKind::Hoe, Tier::Wood), 1);
    check(&hoe, &PLAYER, &[("", GRAY), main, (" 1 Attack Damage", DARK_GREEN), (" 1 Attack Speed", DARK_GREEN)]);
    // `/attribute @s attack_damage base set 3` raises what it shows.
    let strong = Viewer { bases: Some([3.0, 4.0]), ..PLAYER };
    assert_eq!(shown(&sword, &strong)[2].0, " 9 Attack Damage");
    // The search tab's index has no player to add.
    let index = Viewer { bases: None, ..PLAYER };
    assert_eq!(shown(&sword, &index)[2..], [("+6 Attack Damage".into(), BLUE), ("-2.4 Attack Speed".into(), RED)]);
    // Efficiency V and Sweeping Edge III, after the item's own lines.
    let mut pick = Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Iron), 1);
    pick.enchants = Enchants::NONE.with(Enchantment::Efficiency, 5);
    check(
        &pick,
        &PLAYER,
        &[
            ("Efficiency V", GRAY),
            ("", GRAY),
            main,
            (" 4 Attack Damage", DARK_GREEN),
            (" 1.2 Attack Speed", DARK_GREEN),
            ("+26 Mining Efficiency", BLUE),
        ],
    );
    // Neither food nor a block has any.
    check(&Stack::new(Item::APPLE, 1), &PLAYER, &[]);
}

#[test]
fn armor_shows_its_points_toughness_and_knockback_resistance() {
    let piece = |p, m| Stack::new(Item::armor(p, m), 1);
    check(
        &piece(ArmorPiece::Chestplate, ArmorMaterial::Netherite),
        &PLAYER,
        &[
            ("", GRAY),
            ("When on Chest:", GRAY),
            ("+8 Armor", BLUE),
            ("+3 Armor Toughness", BLUE),
            ("+1 Knockback Resistance", BLUE),
        ],
    );
    check(
        &piece(ArmorPiece::Leggings, ArmorMaterial::Iron),
        &PLAYER,
        &[("", GRAY), ("When on Legs:", GRAY), ("+5 Armor", BLUE)],
    );
    // The enchantments' attributes follow, in their own group: a helmet's
    // Respiration in "head", its Fire Protection in "armor".
    let mut helmet = piece(ArmorPiece::Helmet, ArmorMaterial::Diamond);
    helmet.enchants = Enchants::NONE.with(Enchantment::Respiration, 3).with(Enchantment::FireProtection, 4);
    let all = shown(&helmet, &PLAYER);
    let at = all.iter().position(|l| l.0 == "When on Head:").unwrap();
    assert_eq!(
        all[at - 1..].iter().map(|(t, c)| (t.as_str(), *c)).collect::<Vec<_>>(),
        [
            ("", GRAY),
            ("When on Head:", GRAY),
            ("+3 Armor", BLUE),
            ("+2 Armor Toughness", BLUE),
            ("+3 Oxygen Bonus", BLUE),
            ("", GRAY),
            ("When worn:", GRAY),
            // Less burning is good, so it is blue.
            ("-60% Burning Time", BLUE),
        ]
    );
}

#[test]
fn a_stacks_own_modifiers_and_display_are_shown() {
    let stick = given(
        "stick[attribute_modifiers=[\
         {type:\"max_health\",amount:4,operation:\"add_value\",id:\"a:b\",slot:\"offhand\"},\
         {type:\"movement_speed\",amount:-0.255,operation:\"add_multiplied_total\",id:\"a:c\",slot:\"any\"},\
         {type:\"scale\",amount:0.5,operation:\"add_multiplied_base\",id:\"a:d\",slot:\"any\"},\
         {type:\"luck\",amount:1,operation:\"add_value\",id:\"a:e\",slot:\"any\",display:{type:\"hidden\"}},\
         {type:\"luck\",amount:1,operation:\"add_value\",id:\"a:f\",slot:\"any\",\
          display:{type:\"override\",value:\"Lucky\"}}]]",
    );
    check(
        &stick,
        &PLAYER,
        &[
            ("", GRAY),
            ("When equipped:", GRAY),
            // `#.##` of 25.5, and grey for a change that is neither good
            // nor bad (`Attribute.Sentiment.NEUTRAL`).
            ("-25.5% Speed", RED),
            ("+50% Scale", GRAY),
            ("Lucky", WHITE),
            ("", GRAY),
            ("When in Off Hand:", GRAY),
            ("+4 Max Health", BLUE),
        ],
    );
    // Its own replace a sword's; taking them away leaves none.
    let bare = given("diamond_sword[!attribute_modifiers]");
    check(&bare, &PLAYER, &[]);
    let hidden = given("diamond_sword[tooltip_display={hidden_components:[\"attribute_modifiers\"]}]");
    check(&hidden, &PLAYER, &[]);
}

#[test]
fn potions_say_what_they_do() {
    let swift = Stack::new(Item::potion(Potion::from_id("strong_swiftness").unwrap()), 1);
    // `Potion.name` is "swiftness" for all three.
    assert_eq!(title(&swift).words(), "Potion of swiftness");
    check(
        &swift,
        &PLAYER,
        &[("Speed II (01:30)", BLUE), ("", GRAY), ("When Applied:", DARK_PURPLE), ("+40% Speed", BLUE)],
    );
    // Turtle Master: `add_multiplied_total` -0.15 a level.
    let turtle = Stack::new(Item::potion(Potion::from_id("turtle_master").unwrap()), 1);
    check(
        &turtle,
        &PLAYER,
        &[
            ("Slowness IV (00:20)", RED),
            ("Resistance III (00:20)", BLUE),
            ("", GRAY),
            ("When Applied:", DARK_PURPLE),
            ("-60% Speed", RED),
        ],
    );
    check(&Stack::new(Item::potion(Potion::WATER), 1), &PLAYER, &[("No Effects", GRAY)]);
    // An instant effect has no time.
    let heal = Stack::new(Item::potion(Potion::from_id("healing").unwrap()), 1);
    check(&heal, &PLAYER, &[("Instant Health", BLUE)]);
}

#[test]
fn tipped_arrows_and_lingering_potions_last_a_part_of_the_time() {
    // `Items.TIPPED_ARROW`: `potion_duration_scale` 0.125 of 3:00 is 0:22.
    let arrow = given("tipped_arrow[potion_contents={potion:\"night_vision\"}]");
    assert_eq!(title(&arrow).words(), "Arrow of night vision");
    check(&arrow, &PLAYER, &[("Night Vision (00:22)", BLUE)]);
    let cloud = given("lingering_potion[potion_contents={potion:\"night_vision\"}]");
    check(&cloud, &PLAYER, &[("Night Vision (00:45)", BLUE)]);
}

#[test]
fn a_potion_of_its_own_shows_its_effects_and_name() {
    let custom = given(
        "potion[potion_contents={custom_name:\"leaping\",custom_effects:[\
         {id:\"strength\",amplifier:4,duration:-1},{id:\"glowing\",duration:200}]}]",
    );
    assert_eq!(title(&custom).words(), "Potion of leaping");
    check(
        &custom,
        &PLAYER,
        &[
            ("Strength V (∞)", BLUE),
            ("Glowing (00:10)", BLUE),
            ("", GRAY),
            ("When Applied:", DARK_PURPLE),
            ("+15 Attack Damage", BLUE),
        ],
    );
    // A stick can hold one too, and `hidden_components` hides it.
    let stick = given("stick[potion_contents={potion:\"healing\"}]");
    check(&stick, &PLAYER, &[("Instant Health", BLUE)]);
    let hidden =
        given("potion[potion_contents={potion:\"healing\"},tooltip_display={hidden_components:[\"potion_contents\"]}]");
    check(&hidden, &PLAYER, &[]);
}

#[test]
fn suspicious_stew_tells_only_the_creative_screen() {
    let stew = given("suspicious_stew[suspicious_stew_effects=[{id:\"night_vision\",duration:100}]]");
    check(&stew, &PLAYER, &[]);
    check(&stew, &CREATIVE, &[("Night Vision (00:05)", BLUE)]);
}

#[test]
fn a_loaded_crossbow_lists_what_it_holds() {
    let bow = given("crossbow[charged_projectiles=[{id:\"arrow\"},{id:\"arrow\"},{id:\"spectral_arrow\"}]]");
    assert_eq!(hover_name(&bow).words(), "Crossbow");
    check(&bow, &PLAYER, &[("Projectile: 2 x Arrow", WHITE), ("Projectile: [Spectral arrow]", WHITE)]);
    let tipped = given(
        "crossbow[charged_projectiles=[{id:\"tipped_arrow\",components:{potion_contents:{potion:\"night_vision\"}}}]]",
    );
    check(&tipped, &PLAYER, &[("Projectile: [Arrow of night vision]", WHITE), ("  Night Vision (00:22)", GRAY)]);
    // `ItemStack.getDisplayName`: the name in its rarity's colour, and in
    // italics when it is the stack's own. What it holds in turn is indented.
    let nested = given(
        "crossbow[charged_projectiles=[{id:\"crossbow\",components:{rarity:\"epic\",custom_name:\"Bow\",\
         charged_projectiles:[{id:\"arrow\"}]}}]]",
    );
    let shown = lines(&nested, &PLAYER);
    check(&nested, &PLAYER, &[("Projectile: [Bow]", WHITE), ("  Projectile: [Arrow]", GRAY)]);
    let style = |at| shown[0].text.style_at(at);
    assert_eq!((style(0).color, style(12).color), (None, Some(crate::text::LIGHT_PURPLE)));
    assert!(style(13).is_italic() && !style(12).is_italic());
}

#[test]
fn an_item_name_of_its_own_and_unbreakable() {
    let named = given("stick[item_name={text:\"Wand\",color:\"red\"},rarity=\"epic\",unbreakable={}]");
    assert_eq!(title(&named).words(), "Wand");
    assert_eq!(named.rarity().color(), crate::text::LIGHT_PURPLE);
    check(&named, &PLAYER, &[("Unbreakable", BLUE)]);
}

/// `SmithingTemplateItem.appendHoverText` and `ArmorTrim.addToTooltip`.
#[test]
fn smithing_templates_say_what_they_go_on_and_trims_what_they_are() {
    let template = |to, of| {
        [("Smithing Template", GRAY), ("", GRAY), ("Applies to:", GRAY), (to, BLUE), ("Ingredients:", GRAY), (of, BLUE)]
    };
    let upgrade = Stack::new(Item::NETHERITE_UPGRADE, 1);
    check(&upgrade, &PLAYER, &template(" Diamond Equipment", " Netherite Ingot"));
    // `Items`: `Rarity.UNCOMMON`, as the plain trims.
    assert_eq!(upgrade.rarity().color(), crate::text::YELLOW);
    let ward = given("ward_armor_trim_smithing_template");
    check(&ward, &PLAYER, &template(" Armor", " Ingots & Crystals"));
    let boots = given("iron_boots[trim={pattern:\"silence\",material:\"amethyst\"}]");
    // `TrimMaterials.AMETHYST` is #9A5CC6.
    let trim = [("Upgrade: ", GRAY), (" Silence Armor Trim", 0x9A5CC6), (" Amethyst Material", 0x9A5CC6)];
    assert_eq!(shown(&boots, &PLAYER)[..3], trim.map(|(t, c)| (t.to_owned(), c)));
}

/// `DecimalFormat("#.##")`.
#[test]
fn numbers_have_at_most_two_decimals() {
    let all = [(1.6, "1.6"), (7.0, "7"), (0.25, "0.25"), (4.666_666, "4.67"), (0.125, "0.12"), (100.0, "100")];
    for (n, text) in all {
        assert_eq!(number(n), text);
    }
}
