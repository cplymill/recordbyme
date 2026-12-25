//! Normalize planar decoder output without passing through JPEG or a file.
//! Keep coded stride separate from the visible size, including on odd crops.
use super::{Picture, Result, error};
use crate::foundation::pixels::pixel_bytes;
use oxideav_core::VideoPlane;
use yuv::{YuvRange, YuvStandardMatrix as Matrix};

pub(super) struct Planes {
    pub size: [u32; 2],
    pub sub: [u32; 2],
    pub full: bool,
    // H.273 matrix coefficients. Zero means planar GBR.
    pub matrix: u8,
    pub data: Vec<VideoPlane>,
}

pub(super) fn reduce(words: Vec<u16>, depth: u32) -> Result<Vec<u8>> {
    if !(8..=16).contains(&depth) {
        return Err("Invalid video bit depth.".into());
    }
    Ok(words
        .into_iter()
        .map(|s| (s >> (depth - 8)) as u8)
        .collect())
}

impl Planes {
    pub fn picture(self) -> Result<Picture> {
        let [width, height] = self.size;
        let len = pixel_bytes(self.size)?;
        let mut rgba = vec![0; len];
        let (color, alpha) = match self.data.as_slice() {
            [.., last] if matches!(self.data.len(), 2 | 4) => {
                (&self.data[..self.data.len() - 1], Some(last))
            }
            p => (p, None),
        };
        let [y, rest @ ..] = color else {
            return Err("Missing luma.".into());
        };
        let stride = |p: &VideoPlane| u32::try_from(p.stride).map_err(error);
        let range = if self.full {
            YuvRange::Full
        } else {
            YuvRange::Limited
        };
        let matrix = match self.matrix {
            1 => Matrix::Bt709,
            9 | 10 => Matrix::Bt2020,
            2 if height >= 720 => Matrix::Bt709,
            _ => Matrix::Bt601,
        };
        if rest.is_empty() {
            let src = yuv::YuvGrayImage {
                y_plane: &y.data,
                y_stride: stride(y)?,
                width,
                height,
            };
            yuv::yuv400_to_rgba(&src, &mut rgba, width * 4, range, matrix).map_err(error)?;
        } else {
            let [u, v] = rest else {
                return Err("Missing chroma.".into());
            };
            let src = yuv::YuvPlanarImage {
                y_plane: &y.data,
                y_stride: stride(y)?,
                u_plane: &u.data,
                u_stride: stride(u)?,
                v_plane: &v.data,
                v_stride: stride(v)?,
                width,
                height,
            };
            if self.matrix == 0 && self.sub == [0, 0] {
                // Identity matrix in 4:4:4 AVC and AV1 stores G, B, R.
                yuv::gbr_to_rgba(&src, &mut rgba, width * 4, range).map_err(error)?;
            } else {
                let convert = match self.sub {
                    [0, 0] => yuv::yuv444_to_rgba,
                    [1, 0] => yuv::yuv422_to_rgba,
                    [1, 1] => yuv::yuv420_to_rgba,
                    _ => return Err("Unsupported chroma sampling.".into()),
                };
                convert(&src, &mut rgba, width * 4, range, matrix).map_err(error)?;
            }
        }
        if let Some(a) = alpha {
            if a.stride < width as usize || a.data.len() / a.stride < height as usize {
                return Err("Incomplete alpha channel.".into());
            }
            for (row, values) in rgba
                .chunks_exact_mut(width as usize * 4)
                .zip(a.data.chunks_exact(a.stride))
            {
                for (pixel, &alpha) in row.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    pixel[3] = alpha
                }
            }
        }
        Ok(Picture::Rgba(rgba, self.size))
    }
}
