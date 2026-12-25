//! The embedded YuNet model runs locally on the avatar worker. A detection
//! belongs to one camera frame. The illustrated mode uses only its pose.
use crate::capture::Pixels;
use windows::{
    AI::MachineLearning::{LearningModel, LearningModelBinding, LearningModelSession, TensorFloat},
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::{E_INVALIDARG, E_UNEXPECTED},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::{HSTRING, Interface, Result},
};

const W: usize = 320;
const H: usize = 192;
const PAD: usize = 6;
const SCALE: usize = 4;

/// Screen-left eye, screen-right eye, nose, then mouth corners in the
/// unmirrored source image. Never infer sample bounds from a smoothed pose.
#[derive(Clone, Copy, Debug)]
pub struct Detection {
    pub pose: Pose,
    pub points: [f32; 10],
    pub confidence: f32,
    pub multiple: bool,
}

impl Detection {
    fn from_grid(points: [f32; 10], confidence: f32) -> Option<Self> {
        let pose = Pose::from_points(points)?;
        let points = std::array::from_fn(|i| {
            let pad = if i % 2 == 1 { PAD } else { 0 };
            (points[i] - pad as f32) * SCALE as f32
        });
        Some(Self {
            pose,
            points,
            confidence,
            multiple: false,
        })
    }

    // Two detections can both overlap a third without overlapping each
    // other. Check the whole group so model output order cannot hide a face.
    fn choose(candidates: &[Self]) -> Option<Self> {
        let mut best = *candidates
            .iter()
            .rev() // Preserve the first grid match on equal scores.
            .max_by(|a, b| a.confidence.total_cmp(&b.confidence))?;
        best.multiple = candidates.iter().enumerate().any(|(i, face)| {
            candidates[..i]
                .iter()
                .any(|other| !face.same_person_area(other))
        });
        Some(best)
    }

    // YuNet reports overlapping candidates at several strides.
    pub fn same_person_area(&self, other: &Self) -> bool {
        let center = |d: &Detection| {
            let [x, y, u, v, ..] = d.points;
            ((x + u) / 2., (y + v) / 2., (x - u).hypot(y - v))
        };
        let (x, y, size) = center(self);
        let (u, v, other_size) = center(other);
        (x - u).hypot(y - v) < 0.6 * size.min(other_size)
            && size.max(other_size) < 1.85 * size.min(other_size)
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub zoom: f32,
}

impl Pose {
    pub fn ease(&mut self, target: Self, fraction: f32) {
        let fraction = fraction.clamp(0., 1.);
        let blend = |a: f32, b: f32| a + (b - a) * fraction;
        self.x = blend(self.x, target.x);
        self.y = blend(self.y, target.y);
        self.yaw = blend(self.yaw, target.yaw);
        self.pitch = blend(self.pitch, target.pitch);
        self.roll = blend(self.roll, target.roll);
        self.zoom = blend(self.zoom, target.zoom);
    }

    // YuNet reports both eyes, the nose, then both mouth corners. Mirror
    // horizontal motion so leaning to your right moves the character right.
    fn from_points(k: [f32; 10]) -> Option<Self> {
        let [lx, ly, rx, ry, nx, ny, mx, my, bx, by] = k;
        let gap = (rx - lx).hypot(ry - ly);
        // Allow partial faces beyond the image but reject corrupt coordinates
        // before they can introduce non-finite values in a smoothed pose.
        if !k
            .as_chunks::<2>()
            .0
            .iter()
            .all(|[x, y]| x.abs() <= (2 * W) as f32 && y.abs() <= (2 * H) as f32)
            || gap < 6.
            || rx <= lx
        {
            return None;
        }
        let eye = [(lx + rx) * 0.5, (ly + ry) * 0.5];
        let mouth = [(mx + bx) * 0.5, (my + by) * 0.5];
        let height = (mouth[0] - eye[0]).hypot(mouth[1] - eye[1]);
        if height < 5. {
            return None;
        }
        // Measure in the face's own axes so a tilt alone does not become a turn.
        let (cos, sin) = ((rx - lx) / gap, (ry - ly) / gap);
        let dx = (eye[0] + mouth[0]) * 0.5 - nx;
        let dy = (eye[1] + mouth[1]) * 0.5 - ny;
        let yaw = ((dx * cos + dy * sin) * 3.6 / gap).clamp(-1., 1.);
        let down = (ny - eye[1]) * cos - (nx - eye[0]) * sin;
        let pitch = ((down / height - 0.55) * 3.8).clamp(-1., 1.);
        Some(Self {
            x: ((W as f32 / 2. - nx) / 108.).clamp(-1., 1.),
            y: ((ny - H as f32 / 2.) / 75.).clamp(-1., 1.),
            roll: (ly - ry).atan2(rx - lx).clamp(-0.56, 0.56),
            zoom: ((gap - 35.) / 85.).clamp(-0.20, 0.25),
            yaw,
            pitch,
        })
    }
}

// The thread calling RoInitialize must also call RoUninitialize.
struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created and dropped once on the same dedicated worker.
        unsafe {
            RoUninitialize();
        }
    }
}

pub struct Tracker {
    session: LearningModelSession,
    binding: LearningModelBinding,
    input: Vec<f32>,
    candidates: Vec<Detection>,
    _apartment: Apartment,
}
impl Tracker {
    pub fn new() -> Result<Self> {
        // SAFETY: this worker owns its COM apartment for the full ML session.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        let apartment = Apartment(std::marker::PhantomData);
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(include_bytes!("../assets/yunet.onnx"))?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let model = LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(
            &stream,
        )?)?;
        let session = LearningModelSession::CreateFromModel(&model)?;
        let binding = LearningModelBinding::CreateFromSession(&session)?;
        Ok(Self {
            session,
            binding,
            input: vec![0.; 3 * W * H],
            candidates: Vec::new(),
            _apartment: apartment,
        })
    }

    pub fn detect(&mut self, frame: &Pixels) -> Result<Option<Detection>> {
        if (frame.width, frame.height, frame.bgra.len()) != (1280, 720, 1280 * 720 * 4) {
            return Err(windows::core::Error::from_hresult(E_INVALIDARG));
        }
        // The source is 16:9. Pad to a multiple of 32 for the three feature
        // maps. Network input is raw BGR channels in planar order.
        for y in 0..(H - PAD * 2) {
            let sy = y * SCALE + SCALE / 2;
            for x in 0..W {
                let sx = x * SCALE + SCALE / 2;
                let p = (sy * frame.width as usize + sx) * 4;
                for c in 0..3 {
                    self.input[c * W * H + (y + PAD) * W + x] = frame.bgra[p + c] as f32;
                }
            }
        }
        let input = TensorFloat::CreateFromShapeArrayAndDataArray(
            &[1, 3, H as i64, W as i64],
            &self.input,
        )?;
        self.binding.Bind(&HSTRING::from("input"), &input)?;
        let result = self.session.Evaluate(&self.binding, &HSTRING::new())?;
        if !result.Succeeded()? {
            return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                result.ErrorStatus()?,
            )));
        }
        let outputs = result.Outputs()?;
        let values = |name: &str, stride: usize| -> Result<Vec<f32>> {
            let data = outputs
                .Lookup(&HSTRING::from(format!("{name}_{stride}")))?
                .cast::<TensorFloat>()?
                .GetAsVectorView()?;
            let mut items = vec![0.; data.Size()? as usize];
            data.GetMany(0, &mut items)?;
            Ok(items)
        };
        self.candidates.clear();
        for stride in [8, 16, 32] {
            let class = values("cls", stride)?;
            let object = values("obj", stride)?;
            let points = values("kps", stride)?;
            let cols = W / stride;
            let cells = cols * (H / stride);
            if (class.len(), object.len(), points.len()) != (cells, cells, cells * 10) {
                return Err(windows::core::Error::from_hresult(E_UNEXPECTED));
            }
            for (i, ((c, o), k)) in class
                .iter()
                .zip(&object)
                .zip(points.as_chunks::<10>().0)
                .enumerate()
            {
                if !c.is_finite() || !o.is_finite() {
                    return Ok(None);
                }
                let score = (c.clamp(0., 1.) * o.clamp(0., 1.)).sqrt();
                if score <= 0.68 {
                    continue;
                }
                let coords = std::array::from_fn(|j| {
                    let cell = if j % 2 == 0 { i % cols } else { i / cols };
                    (cell as f32 + k[j]) * stride as f32
                });
                if let Some(candidate) = Detection::from_grid(coords, score) {
                    self.candidates.push(candidate);
                }
            }
        }
        Ok(Detection::choose(&self.candidates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_coordinates_remove_only_the_vertical_padding() {
        let d = Detection::from_grid(
            [130., 76., 170., 76., 150., 98., 135., 116., 165., 116.],
            0.91,
        )
        .unwrap();
        assert_eq!(
            d.points,
            [520., 280., 680., 280., 600., 368., 540., 440., 660., 440.]
        );
        assert!(
            d.pose.roll.abs() < 0.0001 && d.pose.yaw.abs() < 0.0001 && d.pose.pitch.abs() < 0.0001
        );
        let mut near = d;
        near.points[0] += 6.;
        assert!(d.same_person_area(&near));
        for point in near.points.as_chunks_mut::<2>().0 {
            point[0] += 220.;
        }
        assert!(!d.same_person_area(&near));
    }

    #[test]
    #[ignore = "set STUDIO_TEST_FACE to the public-domain scikit-image astronaut.png"]
    fn distinct_faces_block_live_samples() {
        let photo = image::open(std::env::var_os("STUDIO_TEST_FACE").unwrap())
            .unwrap()
            .to_rgba8();
        let mut canvas = image::RgbaImage::new(1280, 720);
        let mut tracker = Tracker::new().unwrap();
        for x in [120, 680] {
            image::imageops::replace(&mut canvas, &photo, x, 64);
            let mut bgra = canvas.as_raw().clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let frame = Pixels {
                width: 1280,
                height: 720,
                bgra,
            };
            let face = tracker.detect(&frame).unwrap().expect("detect a face");
            assert_eq!(face.multiple, x == 680);
            if x == 680 {
                assert!(crate::live_face::Features::extract(&frame, face).is_none());
            }
        }
    }

    #[test]
    fn overlap_chains_never_allow_real_features_regardless_of_candidate_order() {
        let detect = |offset: f32, confidence| {
            let mut points = [130., 76., 170., 76., 150., 98., 135., 116., 165., 116.];
            for pair in points.as_chunks_mut::<2>().0 {
                pair[0] += offset;
            }
            Detection::from_grid(points, confidence).unwrap()
        };
        let (a, b, c) = (detect(0., 0.8), detect(15., 0.9), detect(30., 0.95));
        assert!(a.same_person_area(&b) && b.same_person_area(&c));
        assert!(!a.same_person_area(&c));
        assert!(Detection::choose(&[]).is_none());
        assert_eq!(
            Detection::choose(&[a, detect(8., a.confidence)])
                .unwrap()
                .points,
            a.points
        );
        assert!(!Detection::choose(&[a, b]).unwrap().multiple);
        for faces in [
            [a, b, c],
            [b, a, c],
            [c, b, a],
            [a, c, b],
            [b, c, a],
            [c, a, b],
        ] {
            let d = Detection::choose(&faces).unwrap();
            assert!(d.multiple);
            assert_eq!(d.points, c.points);
        }
        let middle = detect(15., 0.99);
        assert!(Detection::choose(&[a, middle, c]).unwrap().multiple);
    }

    #[test]
    fn invalid_landmarks_cannot_poison_the_smoothed_pose() {
        let valid = [98., 61., 138., 69., 106., 90., 100., 106., 130., 111.];
        for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, f32::MAX] {
            for i in 0..valid.len() {
                let mut points = valid;
                points[i] = bad;
                assert!(Pose::from_points(points).is_none());
            }
        }
    }

    #[test]
    fn landmarks_move_turn_and_tilt_the_head() {
        let p =
            Pose::from_points([98., 61., 138., 69., 106., 90., 100., 106., 130., 111.]).unwrap();
        assert!(p.x > 0. && p.yaw > 0. && p.roll < 0.);
        let mut start = Pose::default();
        start.ease(p, 0.5);
        assert_eq!(start.x, p.x / 2.);
        assert!(Pose::from_points([0.; 10]).is_none());
    }
    #[test]
    fn windows_ml_runs_bundled_model_and_rejects_a_blank_frame() {
        let mut t = Tracker::new().expect("Open YuNet with Windows ML");
        let input = Pixels {
            width: 1280,
            height: 720,
            bgra: vec![16; 1280 * 720 * 4],
        };
        assert!(t.detect(&input).unwrap().is_none());
        assert!(t.detect(&input).unwrap().is_none());
        assert!(
            t.detect(&Pixels {
                width: 0,
                height: 0,
                bgra: Vec::new()
            })
            .is_err()
        );
    }

    #[test]
    #[ignore = "set STUDIO_TEST_FACE to the public-domain scikit-image astronaut.png"]
    fn follows_a_face_across_frames() {
        let photo = image::open(std::env::var_os("STUDIO_TEST_FACE").unwrap())
            .unwrap()
            .to_rgba8();
        let mut tracker = Tracker::new().unwrap();
        let mut sample = |x, y| {
            let mut canvas = image::RgbaImage::new(1280, 720);
            image::imageops::replace(&mut canvas, &photo, x, y);
            let mut bgra = canvas.into_raw();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let pixels = Pixels {
                width: 1280,
                height: 720,
                bgra,
            };
            tracker.detect(&pixels).unwrap().expect("a face").pose
        };
        let before = sample(80, 0);
        let after = sample(720, 192);
        assert!(before.x > 0.5 && after.x < -0.5, "{before:?} {after:?}");
        assert!(after.y > before.y + 0.35);
        let start = std::time::Instant::now();
        for i in 0..30 {
            sample(180 + i * 12, 60);
        }
        println!(
            "30 tracking samples including test composition took {:?}",
            start.elapsed()
        );
    }
}
