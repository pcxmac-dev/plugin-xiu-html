//! Copied from liminal-xiu's xiu-draw tests at f171231 (0BSD). Keep in step at each rev bump.
mod interior;

use lhtml_display_list::DisplayList;
use std::{
    fs,
    io::BufReader,
    path::{Path, PathBuf},
};
use xiu_draw::{HeadlessDevice, Rgba8Image};

fn read_png(path: &Path) -> Rgba8Image {
    let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(
        (info.bit_depth, info.color_type),
        (png::BitDepth::Eight, png::ColorType::Rgba)
    );
    pixels.truncate(info.buffer_size());
    Rgba8Image {
        width: info.width,
        height: info.height,
        pixels,
    }
}

fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut enc = png::Encoder::new(fs::File::create(path).unwrap(), width, height);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().unwrap().write_image_data(pixels).unwrap();
}

fn failures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lhtml-reftest-failures")
}

#[derive(Clone, Copy)]
struct Tolerance {
    class: &'static str,
    channel: u8,
    per_thousand: usize,
}

// D1b comparison ceilings, retained at the f171231 lavapipe bless.
const LIMITS: [Tolerance; 3] = [
    Tolerance {
        class: "software",
        channel: 2,
        per_thousand: 5,
    },
    Tolerance {
        class: "hardware",
        channel: 16,
        per_thousand: 20,
    },
    Tolerance {
        class: "tiny-skia",
        channel: 24,
        per_thousand: 15,
    },
];

fn channel_difference(a: &[u8; 4], b: &[u8; 4]) -> u8 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap()
}

fn dimension_diff(actual: &Rgba8Image, expected: &Rgba8Image) -> Rgba8Image {
    fn pixel(image: &Rgba8Image, x: u32, y: u32) -> Option<&[u8; 4]> {
        (x < image.width && y < image.height)
            .then(|| &image.pixels.as_chunks::<4>().0[y as usize * image.width as usize + x as usize])
    }
    let width = actual.width.max(expected.width);
    let height = actual.height.max(expected.height);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let color = match (pixel(actual, x, y), pixel(expected, x, y)) {
                (Some(a), Some(b)) => {
                    let d = channel_difference(a, b);
                    [d, d, d, 255]
                }
                (Some(_), None) => [255, 0, 255, 255], // magenta for extra pixels
                (None, Some(_)) => [0, 255, 255, 255], // cyan for missing pixels
                (None, None) => [0; 4],
            };
            pixels.extend_from_slice(&color);
        }
    }
    Rgba8Image { width, height, pixels }
}

fn compare(gpu: &HeadlessDevice, name: &str, actual: &Rgba8Image, path: &Path, mask: &[u8], limit: Tolerance) {
    let class = limit.class;
    let write_failure = |width, height, pixels: &[u8]| {
        let folder = failures();
        let prefix = format!("{name}-{class}-{:?}", gpu.adapter.backend);
        write_png(
            &folder.join(format!("{prefix}-actual.png")),
            actual.width,
            actual.height,
            &actual.pixels,
        );
        write_png(&folder.join(format!("{prefix}-diff.png")), width, height, pixels);
    };
    let expected = read_png(path);
    if (actual.width, actual.height) != (expected.width, expected.height) {
        let diff = dimension_diff(actual, &expected);
        write_failure(diff.width, diff.height, &diff.pixels);
        panic!(
            "{name} {class} dimensions: actual {}x{}, expected {}x{}",
            actual.width, actual.height, expected.width, expected.height
        );
    }
    assert_eq!(actual.pixels.len(), mask.len() * 4);
    let mut count = 0;
    let mut maximum = 0;
    let mut interior = [0u8; 2];
    let mut diff = Vec::with_capacity(actual.pixels.len());
    for ((a, b), &allowed) in actual
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.pixels.as_chunks::<4>().0.iter())
        .zip(mask)
    {
        let d = channel_difference(a, b);
        maximum = maximum.max(d);
        count += usize::from(d > 0);
        if (allowed as usize) < interior.len() {
            interior[allowed as usize] = interior[allowed as usize].max(d);
        }
        diff.extend_from_slice(&[d, d, d, 255]);
    }
    let n = mask.len();
    eprintln!(
        "{name} {class} {:?} on {}: max {maximum}, differing {count}/{n}, opaque interior {}, translucent/filtered interior {}",
        gpu.adapter.backend, gpu.adapter.name, interior[0], interior[1]
    );
    if maximum > limit.channel || count * 1000 > n * limit.per_thousand || interior[0] != 0 || interior[1] > 1 {
        write_failure(actual.width, actual.height, &diff);
        panic!("{name} exceeds the {class} pixel limits");
    }
}

pub(super) fn compare_page(gpu: &HeadlessDevice, name: &str, list: &DisplayList, actual: &Rgba8Image, oracle: &Path) {
    let mask = interior::mask(list, actual.width, actual.height);
    let golden = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/goldens")
        .join(format!("{name}.png"));
    let cpu = gpu.adapter.device_type == wgpu::DeviceType::Cpu;
    compare(gpu, name, actual, &golden, &mask, LIMITS[usize::from(!cpu)]);
    compare(gpu, name, actual, oracle, &mask, LIMITS[2]);
}
