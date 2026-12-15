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

    pub fn pgm(&self, scale: usize) -> Vec<u8> {
        let (width, height) = (self.width * scale + 16, self.height * scale + 16);
        let mut bytes = format!("P5\n{width} {height}\n255\n").into_bytes();
        let edge = self.pixel(0, 0);
        let samples = |length: usize| {
            (0..length * scale)
                .map(|i| {
                    let pos = (i as f64 + 0.5) / scale as f64 - 0.5;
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
        let (xs, ys) = (samples(self.width), samples(self.height));
        bytes.extend(std::iter::repeat_n(edge, width * 8));
        for py in ys {
            bytes.extend(std::iter::repeat_n(edge, 8));
            for px in &xs {
                let value: f64 = py
                    .iter()
                    .flat_map(|&(y, yw)| {
                        px.iter()
                            .map(move |&(x, xw)| f64::from(self.pixel(x, y)) * xw * yw)
                    })
                    .sum();
                bytes.push(value.round().clamp(0.0, 255.0) as u8);
            }
            bytes.extend(std::iter::repeat_n(edge, 8));
        }
        bytes.extend(std::iter::repeat_n(edge, width * 8));
        bytes
    }
}

pub(super) struct Match {
    pub point: [usize; 2],
    score: f64,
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
    fn new(image: &Pixels, stride: usize) -> Self {
        let mut pixels: Vec<_> = (0..image.height)
            .step_by(stride)
            .flat_map(|y| {
                (0..image.width)
                    .step_by(stride)
                    .map(move |x| (x, y, f64::from(image.pixel(x, y))))
            })
            .collect();
        let mean = pixels.iter().map(|p| p.2).sum::<f64>() / pixels.len() as f64;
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

    fn score(&self, image: &Pixels, x: usize, y: usize, full: bool) -> f64 {
        let mut sum = 0.0;
        let mut squares = 0.0;
        let mut cross = 0.0;
        for &(dx, dy, reference) in &self.pixels {
            let value = f64::from(image.pixel(x + dx, y + dy));
            sum += value;
            squares += value * value;
            cross += value * reference;
        }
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
}

impl Template {
    pub fn new(image: &Pixels) -> Option<Self> {
        let full = Sample::new(image, 1);
        let stride = (image.width.min(image.height) / 5).clamp(1, 4);
        let rough = Sample::new(image, stride);
        (full.energy > 81.0 * full.pixels.len() as f64).then_some(Self {
            size: [image.width, image.height],
            full,
            rough,
        })
    }

    pub fn locate(&self, image: &Pixels, area: Rect, min_score: f64) -> Option<Match> {
        let [width, height] = self.size;
        if !image.contains(area) || area.2 < width || area.3 < height {
            return None;
        }
        let (right, bottom) = area.end();
        let mut matches = Vec::new();
        for y in area.1..=bottom - height {
            for x in area.0..=right - width {
                if self.rough.energy > 0.0
                    && self.rough.score(image, x, y, false) < min_score - 0.19
                {
                    continue;
                }
                let score = self.full.score(image, x, y, true);
                if score >= min_score {
                    matches.push(Match {
                        point: [x + width / 2, y + height / 2],
                        score,
                    });
                }
            }
        }
        let best = matches.iter().max_by(|a, b| a.score.total_cmp(&b.score))?;
        if matches.iter().any(|hit| {
            hit.point[0].abs_diff(best.point[0]) > width / 2
                || hit.point[1].abs_diff(best.point[1]) > height / 2
        }) {
            return None;
        }
        Some(Match {
            point: best.point,
            score: best.score,
        })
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
