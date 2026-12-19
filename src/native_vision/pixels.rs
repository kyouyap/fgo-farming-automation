use anyhow::{Context, Result, ensure};
use std::io::{BufReader, Read, Seek};

#[derive(Debug, Clone, Copy)]
pub(super) struct Rect(pub usize, pub usize, pub usize, pub usize);

impl Rect {
    pub fn end(self) -> (usize, usize) {
        (self.0.saturating_add(self.2), self.1.saturating_add(self.3))
    }
}

pub(super) struct Pixels {
    pub width: usize,
    pub height: usize,
    data: Vec<u8>,
}

impl Pixels {
    pub fn read(input: impl Read + Seek) -> Result<Self> {
        let (info, bytes) = decode(input)?;
        Self::from_decoded(&info, &bytes)
    }

    pub(super) fn from_decoded(info: &png::OutputInfo, bytes: &[u8]) -> Result<Self> {
        let gray = match info.color_type {
            png::ColorType::Rgb | png::ColorType::Rgba => false,
            png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha => true,
            _ => anyhow::bail!("unsupported PNG color format"),
        };
        let data = bytes[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .map(|p| {
                if gray {
                    p[0]
                } else {
                    ((77 * u32::from(p[0]) + 150 * u32::from(p[1]) + 29 * u32::from(p[2])) >> 8)
                        as u8
                }
            })
            .collect();
        Ok(Self {
            width: info.width as usize,
            height: info.height as usize,
            data,
        })
    }

    pub(super) fn rgb(
        info: &png::OutputInfo,
        bytes: &[u8],
        area: Rect,
        size: [usize; 2],
    ) -> Result<Vec<u8>> {
        let n = info.color_type.samples();
        let width = info.width as usize;
        let (right, bottom) = area.end();
        ensure!(
            right <= width && bottom <= info.height as usize,
            "invalid image area"
        );
        Ok(Self::convert_rgb(bytes, width, n, area, size, false))
    }

    pub(super) fn resize_rgb(bytes: &[u8], width: usize, area: Rect, size: [usize; 2]) -> Vec<u8> {
        Self::convert_rgb(bytes, width, 3, area, size, true)
    }

    fn convert_rgb(
        bytes: &[u8],
        width: usize,
        n: usize,
        area: Rect,
        size: [usize; 2],
        cubic: bool,
    ) -> Vec<u8> {
        // The mirror usually supplies packed RGB(A) at 1x or 2x. Preserve
        // the same rounding as half_size without allocating color planes.
        if n >= 3
            && (size == [area.2, area.3]
                || (!cubic
                    && size == [area.2 / 2, area.3 / 2]
                    && area.2.is_multiple_of(2)
                    && area.3.is_multiple_of(2)))
        {
            return match n {
                3 => Self::packed_rgb::<3>(bytes, width, area, size),
                4 => Self::packed_rgb::<4>(bytes, width, area, size),
                _ => unreachable!(),
            };
        }
        Self::planar_rgb(bytes, width, n, area, size, cubic)
    }

    fn packed_rgb<const N: usize>(
        bytes: &[u8],
        width: usize,
        area: Rect,
        size: [usize; 2],
    ) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(size[0] * size[1] * 3);
        let row = |y: usize| {
            let start = ((area.1 + y) * width + area.0) * N;
            &bytes[start..start + area.2 * N]
        };
        if area.2 == size[0] {
            for y in 0..area.3 {
                if N == 3 {
                    rgb.extend_from_slice(row(y));
                } else {
                    for pixel in row(y).chunks_exact(N) {
                        rgb.extend_from_slice(&pixel[..3]);
                    }
                }
            }
        } else {
            for y in 0..size[1] {
                let top = row(y * 2).chunks_exact(2 * N);
                let bottom = row(y * 2 + 1).chunks_exact(2 * N);
                for (a, b) in top.zip(bottom) {
                    for c in 0..3 {
                        let sum = u16::from(a[c])
                            + u16::from(a[c + N])
                            + u16::from(b[c])
                            + u16::from(b[c + N]);
                        rgb.push(((sum + 2) / 4) as u8);
                    }
                }
            }
        }
        rgb
    }

    fn planar_rgb(
        bytes: &[u8],
        width: usize,
        n: usize,
        area: Rect,
        size: [usize; 2],
        cubic: bool,
    ) -> Vec<u8> {
        let (right, bottom) = area.end();
        let mut rgb = vec![0; size[0] * size[1] * 3];
        for channel in 0..3 {
            let offset = if n >= 3 { channel } else { 0 };
            let data = (area.1..bottom)
                .flat_map(|y| (area.0..right).map(move |x| bytes[(y * width + x) * n + offset]))
                .collect();
            let plane = Self {
                width: area.2,
                height: area.3,
                data,
            };
            let plane = match size {
                [w, h] if w == area.2 && h == area.3 => plane,
                [w, h] if cubic => plane.resize_cubic(w, h),
                [w, h] if w * 2 == area.2 && h * 2 == area.3 => plane.half_size(),
                [w, h] => plane.resize_area(w, h),
            };
            for (pixel, value) in rgb.chunks_exact_mut(3).zip(plane.data) {
                pixel[channel] = value;
            }
        }
        rgb
    }

    pub(super) fn color_difference(rgb: &[u8], width: usize, high: usize, low: usize) -> Self {
        Self {
            width,
            height: rgb.len() / (width * 3),
            data: rgb
                .chunks_exact(3)
                .map(|pixel| pixel[high].saturating_sub(pixel[low]))
                .collect(),
        }
    }

    pub fn contains(&self, rect: Rect) -> bool {
        let (right, bottom) = rect.end();
        rect.2 > 0 && rect.3 > 0 && right <= self.width && bottom <= self.height
    }

    pub fn pixel(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    pub fn patch(&self, rect: Rect) -> Option<Self> {
        if !self.contains(rect) {
            return None;
        }
        let Rect(x, y, width, height) = rect;
        let data = (y..y + height)
            .flat_map(|row| self.data[row * self.width + x..][..width].iter().copied())
            .collect();
        Some(Self {
            width,
            height,
            data,
        })
    }

    // Suppress the darker HUD background without discarding the digit's
    // antialiased edges. Use the same transform for reference and frame.
    pub(super) fn hud_digit_contrast(mut self) -> Self {
        for value in &mut self.data {
            *value = (u16::from(value.saturating_sub(105)) * 255 / 150) as u8;
        }
        self
    }

    pub(super) fn dimmed(mut self, percent: u16) -> Self {
        for value in &mut self.data {
            *value = ((u16::from(*value) * percent + 50) / 100) as u8;
        }
        self
    }

    pub fn half_size(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let data = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    let (x, y) = (x * 2, y * 2);
                    let sum = u16::from(self.pixel(x, y))
                        + u16::from(self.pixel(x + 1, y))
                        + u16::from(self.pixel(x, y + 1))
                        + u16::from(self.pixel(x + 1, y + 1));
                    ((sum + 2) / 4) as u8
                })
            })
            .collect();
        Self {
            width,
            height,
            data,
        }
    }

    pub fn resize_area(&self, width: usize, height: usize) -> Self {
        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let left = x * self.width / width;
                let right = ((x + 1) * self.width).div_ceil(width);
                let top = y * self.height / height;
                let bottom = ((y + 1) * self.height).div_ceil(height);
                // Edge pixels cover only a fraction of a destination pixel.
                let mut sum = 0u64;
                for sy in top..bottom {
                    let dy = ((sy + 1) * height).min((y + 1) * self.height)
                        - (sy * height).max(y * self.height);
                    for sx in left..right {
                        let dx = ((sx + 1) * width).min((x + 1) * self.width)
                            - (sx * width).max(x * self.width);
                        sum += u64::from(self.pixel(sx, sy)) * (dx * dy) as u64;
                    }
                }
                let area = (self.width * self.height) as u64;
                data.push(((sum + area / 2) / area) as u8);
            }
        }
        Self {
            width,
            height,
            data,
        }
    }

    pub(super) fn map(&self, f: impl Fn(u8) -> u8) -> Self {
        Self {
            width: self.width,
            height: self.height,
            data: self.data.iter().copied().map(f).collect(),
        }
    }

    pub(super) fn resize_cubic(&self, width: usize, height: usize) -> Self {
        let samples = |length: usize, target: usize| {
            (0..target)
                .map(|i| {
                    let pos = (i as f64 + 0.5) * length as f64 / target as f64 - 0.5;
                    let base = pos.floor() as isize;
                    [-1, 0, 1, 2].map(|delta| {
                        let source = base + delta;
                        let distance = (pos - source as f64).abs();
                        let weight = if distance <= 1.0 {
                            ((1.25 * distance - 2.25) * distance) * distance + 1.0
                        } else {
                            ((-0.75 * distance + 3.75) * distance - 6.0) * distance + 3.0
                        };
                        (source.clamp(0, length as isize - 1) as usize, weight)
                    })
                })
                .collect::<Vec<_>>()
        };
        let (xs, ys) = (samples(self.width, width), samples(self.height, height));
        // Separable cubic interpolation. Share the horizontally resampled lines.
        let mut lines = Vec::with_capacity(width * self.height);
        for line in self.data.chunks_exact(self.width) {
            for px in &xs {
                lines.push(px.iter().map(|&(x, w)| f64::from(line[x]) * w).sum::<f64>());
            }
        }
        let mut data = Vec::with_capacity(width * height);
        for py in ys {
            for x in 0..width {
                let value = py
                    .iter()
                    .map(|&(y, w)| lines[y * width + x] * w)
                    .sum::<f64>();
                data.push(value.round().clamp(0., 255.) as u8);
            }
        }
        Self {
            width,
            height,
            data,
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.data
    }
}

pub(super) struct Match {
    pub point: [usize; 2],
    pub(super) score: f64,
}

pub(super) struct Template {
    size: [usize; 2],
    full: Sample,
    rough: Sample,
}

struct Sample {
    pixels: Vec<(usize, usize, f64)>,
    mean: f64,
    energy: f64,
}

impl Sample {
    fn new(image: &Pixels, stride: usize, mask: Option<&Pixels>) -> Self {
        let mut pixels: Vec<_> = (0..image.height)
            .step_by(stride)
            .flat_map(|y| {
                (0..image.width)
                    .step_by(stride)
                    .filter(move |&x| mask.is_none_or(|m| m.pixel(x, y) > 100))
                    .map(move |x| (x, y, f64::from(image.pixel(x, y))))
            })
            .collect();
        let mean = pixels.iter().map(|p| p.2).sum::<f64>() / pixels.len().max(1) as f64;
        for (_, _, value) in &mut pixels {
            *value -= mean;
        }
        let energy = pixels.iter().map(|p| p.2 * p.2).sum();
        Self {
            pixels,
            mean,
            energy,
        }
    }

    fn score(&self, values: impl Iterator<Item = (u8, f64)>, full: bool) -> f64 {
        let mut sum = 0.0;
        let mut squares = 0.0;
        let mut cross = 0.0;
        for (value, reference) in values {
            let value = f64::from(value);
            sum += value;
            squares += value * value;
            cross += value * reference;
        }
        self.finish(sum, squares, cross, full)
    }

    // Advance four adjacent candidates together. Each lane retains the scalar
    // accumulation order, including masked samples and low-contrast rejection.
    fn neighbors(&self, pixels: &[u8], offsets: &[(usize, f64)]) -> [f64; 4] {
        let mut sums = [0.; 4];
        let mut squares = [0.; 4];
        let mut cross = [0.; 4];
        for &(index, reference) in offsets {
            let chunk = &pixels[index..index + 4];
            for lane in 0..4 {
                let value = f64::from(chunk[lane]);
                sums[lane] += value;
                squares[lane] += value * value;
                cross[lane] += value * reference;
            }
        }
        std::array::from_fn(|i| self.finish(sums[i], squares[i], cross[i], false))
    }
    fn finish(&self, sum: f64, squares: f64, cross: f64, full: bool) -> f64 {
        let n = self.pixels.len() as f64;
        let energy = squares - sum * sum / n;
        // A dimmed or blank HUD must not qualify through correlation alone.
        if energy <= 0.
            || (full && ((sum / n - self.mean).abs() > 24.0 || energy < self.energy * 0.38))
        {
            return 0.0;
        }
        cross / (self.energy * energy).sqrt()
    }

    fn score_at(&self, image: &Pixels, x: usize, y: usize, full: bool) -> f64 {
        self.score(
            self.pixels
                .iter()
                .map(|&(dx, dy, reference)| (image.pixel(x + dx, y + dy), reference)),
            full,
        )
    }
}

impl Template {
    pub fn new(image: &Pixels) -> Option<Self> {
        Self::masked(image, None)
    }

    pub(super) fn read(file: std::fs::File) -> Result<Option<Self>> {
        Ok(Self::new(&Pixels::read(file)?))
    }

    pub(super) fn size(&self) -> [usize; 2] {
        self.size
    }

    pub(super) fn fits(&self, Rect(_, _, width, height): Rect) -> bool {
        self.size[0] <= width && self.size[1] <= height
    }

    pub(super) fn icon(path: &std::path::Path, width: usize, height: usize) -> Result<Self> {
        let (info, bytes) = decode(std::fs::File::open(path)?)?;
        Self::decoded_icon(&info, &bytes, [width, height])
    }

    pub(super) fn decoded_icon(
        info: &png::OutputInfo,
        bytes: &[u8],
        [width, height]: [usize; 2],
    ) -> Result<Self> {
        let original = Pixels::from_decoded(info, bytes)?;
        let alpha = (info.color_type == png::ColorType::Rgba).then(|| {
            Pixels {
                width: original.width,
                height: original.height,
                data: bytes.chunks_exact(4).map(|p| p[3]).collect(),
            }
            .resize_area(width, height)
        });
        Self::masked(&original.resize_area(width, height), alpha.as_ref()).context("invalid icon")
    }

    fn masked(image: &Pixels, mask: Option<&Pixels>) -> Option<Self> {
        let full = Sample::new(image, 1, mask);
        let stride = (image.width.min(image.height) / 5).max(1);
        let rough = Sample::new(image, stride, mask);
        (full.energy > 81.0 * full.pixels.len() as f64).then_some(Self {
            size: [image.width, image.height],
            full,
            rough,
        })
    }

    pub fn locate(&self, image: &Pixels, area: Rect, min_score: f64) -> Option<Match> {
        self.locate_with_uniqueness(image, area, min_score)
            .and_then(|(hit, unique)| unique.then_some(hit))
    }
    pub(super) fn locate_best(&self, image: &Pixels, area: Rect, min_score: f64) -> Option<Match> {
        self.find(image, area, min_score, false).map(|(hit, _)| hit)
    }
    pub(super) fn locate_with_uniqueness(
        &self,
        image: &Pixels,
        area: Rect,
        min_score: f64,
    ) -> Option<(Match, bool)> {
        self.find(image, area, min_score, true)
    }
    fn find(
        &self,
        image: &Pixels,
        area: Rect,
        min_score: f64,
        check_uniqueness: bool,
    ) -> Option<(Match, bool)> {
        let [width, height] = self.size;
        if !image.contains(area) || !self.fits(area) {
            return None;
        }
        let (right, bottom) = area.end();
        let uses_rough = self.rough.pixels.len() >= 16 && self.rough.energy > 0.0;
        let rough_offsets = (uses_rough && (area.2 > width || area.3 > height)).then(|| {
            self.rough
                .pixels
                .iter()
                .map(|&(dx, dy, reference)| (dy * image.width + dx, reference))
                .collect::<Vec<_>>()
        });
        let mut matches = Vec::new();
        for y in area.1..=bottom - height {
            let mut check = |x| {
                let score = self.full.score_at(image, x, y, true);
                if score >= min_score {
                    matches.push(Match {
                        point: [x + width / 2, y + height / 2],
                        score,
                    });
                }
            };
            let mut x = area.0;
            let end = right - width + 1;
            if let Some(offsets) = &rough_offsets {
                while end - x >= 4 {
                    let scores = self
                        .rough
                        .neighbors(&image.data[y * image.width + x..], offsets);
                    for score in scores {
                        if score >= min_score - 0.19 {
                            check(x);
                        }
                        x += 1;
                    }
                }
            }
            for x in x..end {
                if !uses_rough || self.rough.score_at(image, x, y, false) >= min_score - 0.19 {
                    check(x);
                }
            }
        }
        let best = matches.iter().max_by(|a, b| a.score.total_cmp(&b.score))?;
        let unique = !check_uniqueness
            || matches.iter().all(|hit| {
                hit.point[0].abs_diff(best.point[0]) <= width / 2
                    && hit.point[1].abs_diff(best.point[1]) <= height / 2
            });
        Some((
            Match {
                point: best.point,
                score: best.score,
            },
            unique,
        ))
    }
}

pub(super) fn decode(input: impl Read + Seek) -> Result<(png::OutputInfo, Vec<u8>)> {
    let mut decoder = png::Decoder::new(BufReader::new(input));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_limits(png::Limits {
        bytes: 32 * 1024 * 1024,
    });
    let mut reader = decoder.read_info()?;
    ensure!(!reader.info().is_animated(), "animated PNG");
    let size = reader.output_buffer_size().context("PNG too large")?;
    ensure!(size <= 32 * 1024 * 1024, "decoded PNG exceeds 32 MiB");
    let mut bytes = vec![0; size];
    let info = reader.next_frame(&mut bytes)?;
    reader.finish()?;
    Ok((info, bytes))
}

pub(crate) fn crop_png(
    png: &[u8],
    expected_size: [u32; 2],
    [x, y, width, height]: [u32; 4],
) -> Result<Vec<u8>> {
    use std::io::Write;
    let (info, pixels) = decode(std::io::Cursor::new(png))?;
    ensure!(
        [info.width, info.height] == expected_size,
        "保存する画像の寸法が不一致です"
    );
    ensure!(
        width > 0
            && height > 0
            && x.checked_add(width)
                .is_some_and(|right| right <= info.width)
            && y.checked_add(height)
                .is_some_and(|bottom| bottom <= info.height),
        "戦利品画像のゲーム領域が範囲外です"
    );
    let channels = info.color_type.samples();
    let start = x as usize * channels;
    let end = start + width as usize * channels;
    let mut image = Vec::new();
    let mut encoder = png::Encoder::new(&mut image, width, height);
    encoder.set_color(info.color_type);
    encoder.set_depth(info.bit_depth);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer()?;
    for row in pixels
        .chunks_exact(info.line_size)
        .skip(y as usize)
        .take(height as usize)
    {
        stream.write_all(&row[start..end])?;
    }
    stream.finish()?;
    writer.finish()?;
    Ok(image)
}

pub(crate) fn recording_rgb(
    png: &[u8],
    expected_size: [u32; 2],
    rect: [u32; 4],
    size: [usize; 2],
) -> Result<Vec<u8>> {
    let (info, mut pixels) = decode(std::io::Cursor::new(png))?;
    ensure!(
        [info.width, info.height] == expected_size,
        "録画画像の寸法が不一致です"
    );
    if matches!(
        info.color_type,
        png::ColorType::Rgba | png::ColorType::GrayscaleAlpha
    ) {
        for pixel in pixels[..info.buffer_size()].chunks_exact_mut(info.color_type.samples()) {
            let (opacity, color) = pixel.split_last_mut().unwrap();
            for channel in color {
                *channel = (u16::from(*channel) * u16::from(*opacity) / 255) as u8;
            }
        }
    }
    let [x, y, width, height] = rect.map(|n| n as usize);
    Pixels::rgb(&info, &pixels, Rect(x, y, width, height), size)
}

pub(crate) fn validate_template(path: &std::path::Path) -> Result<()> {
    let (info, bytes) = decode(std::fs::File::open(path)?)?;
    let stride = info.color_type.samples();
    let channels = if stride <= 2 { 1 } else { 3 };
    let mut sums = [0u64; 3];
    let mut squares = [0u64; 3];
    for pixel in bytes[..info.buffer_size()].chunks_exact(stride) {
        for i in 0..channels {
            let value = u64::from(pixel[i]);
            sums[i] += value;
            squares[i] += value * value;
        }
    }
    let n = u128::from(info.width) * u128::from(info.height);
    ensure!(
        (0..channels).any(|i| u128::from(squares[i]) * n >= u128::from(sums[i]).pow(2) + 9 * n * n),
        "画像の濃淡が不足しています"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_crops_match_planar_channels_with_padding_and_alpha() {
        for n in 1..=4 {
            let bytes = (0..79 * 47 * n)
                .map(|i| ((i * 73 + i * i * 11 + 81) % 256) as u8)
                .collect::<Vec<_>>();
            for area in [Rect(7, 3, 72, 44), Rect(1, 0, 73, 45), Rect(0, 0, 2, 2)] {
                for size in [[area.2, area.3], [area.2 / 2, area.3 / 2], [9, 7]] {
                    for cubic in [false, true] {
                        assert_eq!(
                            Pixels::convert_rgb(&bytes, 79, n, area, size, cubic),
                            Pixels::planar_rgb(&bytes, 79, n, area, size, cubic)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn neighboring_scores_match_scalar_even_at_last_column() {
        let image = Pixels {
            width: 41,
            height: 25,
            data: (0..41 * 25)
                .map(|i| ((i * i * 13 + i * 19) % 251) as u8)
                .collect(),
        };
        let patch = image.patch(Rect(3, 0, 19, 20)).unwrap();
        let mask = patch.map(|v| if v % 5 == 0 { 0 } else { 255 });
        let sample = Sample::new(&patch, 2, Some(&mask));
        let offsets = sample
            .pixels
            .iter()
            .map(|&(x, y, v)| (y * image.width + x, v))
            .collect::<Vec<_>>();
        for x in 0..=19 {
            let scores = sample.neighbors(&image.data[5 * 41 + x..], &offsets);
            for (i, score) in scores.into_iter().enumerate() {
                assert_eq!(
                    score.to_bits(),
                    sample.score_at(&image, x + i, 5, false).to_bits()
                );
            }
        }
        assert_eq!(sample.neighbors(&vec![32; 41 * 25], &offsets), [0.; 4]);
    }

    #[test]
    fn template_search_preserves_scores_and_rejects_separated_duplicates() {
        let (width, height) = (31, 23);
        let needle = Pixels {
            width,
            height,
            data: (0..width * height)
                .map(|i| ((i * i * 37 + i * 103) % 251) as u8)
                .collect(),
        };
        let mask = needle.map(|value| if value % 7 == 0 { 0 } else { 255 });
        let template = Template::masked(&needle, Some(&mask)).unwrap();
        let mut image = Pixels {
            width: 159,
            height: 107,
            data: vec![97; 159 * 107],
        };
        let draw = |image: &mut Pixels, x, y| {
            for row in 0..height {
                let start = (y + row) * image.width + x;
                image.data[start..start + width]
                    .copy_from_slice(&needle.data[row * width..(row + 1) * width]);
            }
        };
        draw(&mut image, 27, 21);
        let search = Rect(9, 13, 121, 83);
        let exact = template
            .locate(&image, Rect(27, 21, width, height), 0.98)
            .unwrap();
        let found = template.locate(&image, search, 0.98).unwrap();
        assert_eq!(found.point, exact.point);
        assert_eq!(found.score.to_bits(), exact.score.to_bits());

        draw(&mut image, 84, 58);
        assert!(template.locate(&image, search, 0.98).is_none());
        let last = template.locate_best(&image, search, 0.98).unwrap();
        assert_eq!(last.point, [84 + width / 2, 58 + height / 2]);
        assert_eq!(last.score.to_bits(), exact.score.to_bits());
    }
}
