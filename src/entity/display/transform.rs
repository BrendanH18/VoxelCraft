//! The two SNBT forms of a display transformation. Commands always read
//! back the four parts, even after supplying a row-major matrix.

use glam::{DVec3, Mat3, Mat4, Quat, Vec3};

use crate::nbt::{Compound, Tag};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transformation {
    pub translation: Vec3,
    pub left: Quat,
    pub scale: Vec3,
    pub right: Quat,
}

impl Default for Transformation {
    fn default() -> Self {
        Self { translation: Vec3::ZERO, left: Quat::IDENTITY, scale: Vec3::ONE, right: Quat::IDENTITY }
    }
}

fn vector<const N: usize>(tag: &Tag) -> Option<[f32; N]> {
    let Tag::List(values) = tag else { return None };
    let mut array = [0.; N];
    if values.len() != N {
        return None;
    }
    for (v, tag) in array.iter_mut().zip(values) {
        *v = tag.as_f64()? as f32;
        if !v.is_finite() {
            return None;
        }
    }
    Some(array)
}

/// `ExtraCodecs.QUATERNIONF`: components in xyzw order, or angle in
/// radians and a rotation axis.
fn quaternion(tag: &Tag) -> Option<Quat> {
    if let Tag::Compound(c) = tag {
        let axis = Vec3::from_array(vector(c.get("axis")?)?).try_normalize()?;
        let angle = c.number("angle")? as f32;
        return angle.is_finite().then(|| Quat::from_axis_angle(axis, angle));
    }
    let q = Quat::from_array(vector(tag)?);
    let n = q.length();
    // Save files, snapshots and unrelated /data edits read our own
    // rounded unit quaternions. Repeatedly dividing by a length one ULP
    // off unity can alternate between two orientations, which would
    // restart a running transition on every edit.
    if (n - 1.).abs() <= f32::EPSILON { Some(q) } else { (n > 0.0 && n.is_finite()).then(|| q / n) }
}

impl Transformation {
    pub fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.left, self.translation) * Mat4::from_quat(self.right)
    }

    pub(super) fn interpolate(self, end: Self, t: f32) -> Self {
        Self {
            translation: self.translation.lerp(end.translation, t),
            left: self.left.slerp(end.left, t),
            scale: self.scale.lerp(end.scale, t),
            right: self.right.slerp(end.right, t),
        }
    }

    pub(super) fn tag(self) -> Tag {
        let mut c = Compound::new();
        c.put("translation", Tag::floats(&self.translation.to_array()));
        c.put("left_rotation", Tag::floats(&self.left.to_array()));
        c.put("scale", Tag::floats(&self.scale.to_array()));
        c.put("right_rotation", Tag::floats(&self.right.to_array()));
        Tag::Compound(c)
    }

    pub(super) fn read(tag: &Tag) -> Option<Self> {
        if let Tag::Compound(c) = tag {
            return Some(Self {
                translation: Vec3::from_array(vector(c.get("translation")?)?),
                left: quaternion(c.get("left_rotation")?)?,
                scale: Vec3::from_array(vector(c.get("scale")?)?),
                right: quaternion(c.get("right_rotation")?)?,
            });
        }
        let m = Mat4::from_cols_array(&vector(tag)?).transpose();
        let factor = m.w_axis.w.recip();
        let m = m * factor;
        if !m.is_finite() {
            return None;
        }
        let (left, scale, right) = decompose(Mat3::from_mat4(m));
        scale.is_finite().then(|| Self { translation: m.w_axis.truncate(), left, scale, right })
    }
}

/// One-sided Jacobi SVD. Rotating pairs of columns to orthogonality
/// separates a shear into two rotations and a nonuniform scale. Keep
/// both bases right-handed (a reflection belongs in the signed scale).
/// This runs only when a command supplies the matrix form.
fn decompose(matrix: Mat3) -> (Quat, Vec3, Quat) {
    let mut a = [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|v| v.as_dvec3());
    let mut v = [DVec3::X, DVec3::Y, DVec3::Z];
    for _ in 0..8 {
        let mut done = true;
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let (aa, bb, ab) = (a[i].length_squared(), a[j].length_squared(), a[i].dot(a[j]));
            if ab.abs() <= 1e-12 * (aa * bb).sqrt() {
                continue;
            }
            done = false;
            let tau = (bb - aa) / (2.0 * ab);
            let t = tau.signum() / (tau.abs() + tau.hypot(1.0));
            let c = 1.0 / t.hypot(1.0);
            let s = t * c;
            for columns in [&mut a, &mut v] {
                let (p, q) = (columns[i], columns[j]);
                columns[i] = c * p - s * q;
                columns[j] = s * p + c * q;
            }
        }
        if done {
            break;
        }
    }
    // A zero scale leaves one or more basis vectors unspecified. Complete
    // those from the remaining columns instead of normalizing a zero.
    let mut axes = [0, 1, 2];
    axes.sort_by(|&i, &j| a[j].length_squared().total_cmp(&a[i].length_squared()));
    let [i, j, k] = axes;
    let mut u = [DVec3::ZERO; 3];
    u[i] = a[i].normalize_or(DVec3::X);
    u[j] = (a[j] - u[i] * a[j].dot(u[i])).try_normalize().unwrap_or_else(|| u[i].any_orthonormal_vector());
    u[k] = if (i + 1) % 3 == j { u[i].cross(u[j]) } else { u[j].cross(u[i]) };
    let scale = Vec3::from_array(std::array::from_fn(|i| u[i].dot(a[i]) as f32));
    let rotation =
        |[x, y, z]: [DVec3; 3]| Quat::from_mat3(&Mat3::from_cols(x.as_vec3(), y.as_vec3(), z.as_vec3())).normalize();
    (rotation(u), scale, rotation(v).conjugate())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_tripping_a_rotation_does_not_change_it_on_every_edit() {
        let mut axis = Compound::new();
        axis.put("axis", Tag::floats(&[0., 1., 0.]));
        axis.put("angle", Tag::Float(std::f32::consts::FRAC_PI_2));
        let original = quaternion(&Tag::Compound(axis)).unwrap();
        let mut current = original;
        for _ in 0..16 {
            current = quaternion(&Tag::floats(&current.to_array())).unwrap();
            assert_eq!(current, original);
        }
        assert_eq!(quaternion(&Tag::floats(&[0., 0., 0., 3.])), Some(Quat::IDENTITY));
        assert_eq!(quaternion(&Tag::floats(&[0.; 4])), None);
    }

    #[test]
    fn row_major_with_translation_shear_reflection_and_collapsed_axes() {
        for [x, y, z] in [[1., 2., 3.], [-1., 2., 3.], [0., 0., 0.], [0., 0., 2.], [1., 0., 2.]] {
            let rows = [x, y, 0.25, 2., 0., y, x, 3., x, 0., z, 4., 0., 0., 0., 2.];
            let got = Transformation::read(&Tag::floats(&rows)).unwrap();
            assert_eq!(got.translation, Vec3::new(1., 1.5, 2.));
            let wanted = Mat4::from_cols_array(&rows).transpose() * 0.5;
            assert!(got.matrix().abs_diff_eq(wanted, 1e-5), "{got:?}");
            assert!(Transformation::read(&got.tag()).unwrap().matrix().abs_diff_eq(wanted, 1e-5));
        }
        assert!(Transformation::read(&Tag::floats(&[0.; 16])).is_none());
    }
}
