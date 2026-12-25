use super::*;
use crate::{
    art::{Design, LIBRARY},
    avatar_sheet::Picture,
};

fn sample() -> (Pixels, Detection) {
    let mut frame = Pixels {
        width: 1280,
        height: 720,
        bgra: [0, 255, 0, 255].repeat(1280 * 720),
    };
    // Fluorescent green everywhere except the three permitted regions.
    for (x, y, w, h, color) in [
        (520, 280, 54, 31, [255, 0, 0, 255]),
        (680, 280, 54, 31, [0, 0, 255, 255]),
        (600, 449, 88, 55, [255, 0, 255, 255]),
    ] {
        for j in y - h..=y + h {
            for i in x - w..=x + w {
                let start = (j * 1280 + i) * 4;
                frame.bgra[start..start + 4].copy_from_slice(&color);
            }
        }
    }
    let face = Detection {
        pose: Pose::default(),
        confidence: 0.95,
        multiple: false,
        points: [520., 280., 680., 280., 600., 368., 540., 440., 660., 440.],
    };
    (frame, face)
}

#[test]
fn only_feature_regions_reach_the_layer_with_mirrored_eyes_and_soft_edges() {
    let (frame, face) = sample();
    let crops = Features::extract(&frame, face).unwrap();
    for (crop, expected) in crops
        .0
        .iter()
        .zip([[255, 0, 0], [0, 0, 255], [255, 0, 255]])
    {
        let mut partial = 0;
        for &[r, g, b, a] in crop.data().as_chunks::<4>().0 {
            assert_eq!([r, g, b], expected.map(|c| if c == 0 { 0 } else { a }));
            if a > 0 && a < 255 {
                partial += 1;
            }
        }
        assert!(partial > 128);
        assert_eq!(crop.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(
            crop.pixel(crop.width() / 2, crop.height() / 2)
                .unwrap()
                .alpha(),
            255
        );
    }
    // Merely enlarging the destination must never sample additional camera pixels.
    let mut canvas = Pixmap::new(512, 512).unwrap();
    crops.paint(
        &mut canvas,
        Layout([
            [128, 90, 256, 180],
            [384, 90, 256, 180],
            [256, 350, 256, 180],
        ]),
        Transform::identity(),
        Pose::default(),
    );
    assert!(canvas.pixels().iter().all(|pixel| pixel.green() == 0));
    assert_eq!(canvas.pixel(0, 0).unwrap().alpha(), 0);
    assert_eq!(canvas.pixel(128, 90).unwrap().red(), 255);
    assert_eq!(canvas.pixel(384, 90).unwrap().blue(), 255);
}

#[test]
fn rejects_uncertain_ambiguous_or_out_of_frame_landmarks() {
    let (mut frame, face) = sample();
    let reject = |d| assert!(Features::extract(&frame, d).is_none());
    reject(Detection {
        multiple: true,
        ..face
    });
    for confidence in [0.79, 1.1, f32::NAN] {
        reject(Detection { confidence, ..face });
    }
    for (index, bad) in [
        (0, 680.),
        (1, 600.),
        (3, f32::INFINITY),
        (4, 800.),
        (5, 221.),
        (6, 700.),
        (7, 550.),
        (8, f32::NAN),
    ] {
        let mut test = face;
        test.points[index] = bad;
        reject(test);
    }
    for [dx, dy] in [[-475., 0.], [560., 0.], [0., -255.], [0., 230.]] {
        let mut test = face;
        for q in test.points.as_chunks_mut::<2>().0 {
            q[0] += dx;
            q[1] += dy;
        }
        reject(test);
    }
    frame.bgra.pop();
    assert!(Features::extract(&frame, face).is_none());
}

#[test]
fn live_eyes_and_mouth_land_in_their_slots_on_all_templates_and_imports() {
    let (frame, face) = sample();
    let crops = Features::extract(&frame, face).unwrap();
    for item in &LIBRARY {
        let positions = item.layout;
        assert_eq!(
            Layout::parse(&serde_json::to_string(&positions.0).unwrap()),
            Some(positions)
        );
        let art = Picture::template(item);
        for design in [Design::Character(item), Design::Picture(art.into())] {
            let image = design.render_live(Pose::default(), 0., positions, &crops);
            let scale = if matches!(design, Design::Picture(_)) {
                398. / 512.
            } else {
                1.
            };
            let page = |p| (256. + (f32::from(p) - 256.) * scale) as u32;
            for ([x, y, ..], expected) in
                positions
                    .0
                    .into_iter()
                    .zip([[255, 0, 0], [0, 0, 255], [255, 0, 255]])
            {
                let px = image.pixel(page(x), page(y)).unwrap();
                assert_eq!([px.red(), px.green(), px.blue()], expected, "{}", item.name);
            }
            assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
        }
    }
}

#[test]
fn destination_geometry_is_validated_before_use() {
    assert_eq!(
        Layout::parse("[[12,7,24,14],[384,90,256,180],[256,313,151,81]]")
            .unwrap()
            .0[0],
        [12, 7, 24, 14]
    );
    for input in [
        "",
        "[]",
        "[1,2,3]",
        "[[0,0,0,0],[1,1,1,1],[2,2,2,2]]",
        "[[0,0,106,74],[324,219,106,74],[256,313,151,81]]",
        "[[188,219,257,74],[324,219,106,74],[256,313,151,81]]",
        "[[188,219,106,74],[324,219,106,74],[256,472,151,81]]",
    ] {
        assert_eq!(Layout::parse(input), None, "{input}");
    }
    let too_large = format!(
        "{}{}",
        " ".repeat(193),
        serde_json::to_string(&Layout::STANDARD.0).unwrap()
    );
    assert!(Layout::parse(&too_large).is_none());
}
