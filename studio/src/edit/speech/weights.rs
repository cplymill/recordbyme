//! The installed .bin models are original Whisper GGML files, whose header
//! differs from a GGUF or Llama file. Read only data, never model-supplied code.
//! Each tensor is length- and shape-checked before Candle sees it.
use super::Progress;
use candle_core::{
    Device, Error, Result, Tensor,
    quantized::{GgmlDType as D, ggml_file::qtensor_from_ggml},
};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Dimensions {
    pub width: usize,
    pub encoder: usize,
    pub decoder: usize,
    pub bins: usize,
    pub vocab: usize,
    pub context: usize,
}

pub(super) struct Weights {
    pub dims: Dimensions,
    pub vocab: Vec<Vec<u8>>,
    pub filters: Vec<f32>,
    tensors: HashMap<String, Tensor>,
}

fn u32le(r: &mut impl Read) -> Result<usize> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b) as usize)
}

fn bytes(r: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    if n > 4096 {
        candle_core::bail!("Invalid speech vocabulary or weight name.")
    }
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn dtype(n: usize) -> Result<D> {
    Ok(match n {
        0 => D::F32,
        1 => D::F16,
        2 => D::Q4_0,
        3 => D::Q4_1,
        6 => D::Q5_0,
        7 => D::Q5_1,
        8 => D::Q8_0,
        10 => D::Q2K,
        11 => D::Q3K,
        12 => D::Q4K,
        13 => D::Q5K,
        14 => D::Q6K,
        15 => D::Q8K,
        30 => D::BF16,
        _ => candle_core::bail!("Unsupported speech model quantization {n}."),
    })
}

impl Dimensions {
    fn read(r: &mut impl Read) -> Result<Self> {
        if u32le(r)? != 0x67676d6c {
            candle_core::bail!("Choose a Whisper GGML .bin model.")
        }
        let vocab = u32le(r)?;
        let frames = u32le(r)?;
        let width = u32le(r)?;
        let heads = u32le(r)?;
        let encoder = u32le(r)?;
        let context = u32le(r)?;
        let text_width = u32le(r)?;
        let text_heads = u32le(r)?;
        let decoder = u32le(r)?;
        let bins = u32le(r)?;
        let _format = u32le(r)?;
        if !(51864..=51866).contains(&vocab)
            || frames != 1500
            || !(384..=1280).contains(&width)
            || width != text_width
            || heads != text_heads
            || width != heads * 64
            || !(1..=32).contains(&encoder)
            || !(1..=32).contains(&decoder)
            || !(224..=512).contains(&context)
            || !matches!(bins, 80 | 128)
        {
            candle_core::bail!("Unsupported or damaged Whisper model header.")
        }
        let dims = Self {
            width,
            encoder,
            decoder,
            vocab,
            context,
            bins,
        };
        Ok(dims)
    }
    fn elements(self) -> usize {
        let n = self.width;
        // Two convolutions, positions, vocabulary, attention, MLPs, norms
        // and biases. Includes a small allowance for model variants.
        (12 * self.encoder + 16 * self.decoder + 3) * n * n
            + (3 * self.bins
                + 1500
                + self.context
                + self.vocab
                + 32 * (self.encoder + self.decoder)
                + 12)
                * n
    }
}

fn check_memory(need: usize) -> Result<()> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure has the required byte size and is writable.
    if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() && memory.ullAvailPageFile < need as u64
    {
        candle_core::bail!(
            "Not enough available memory for this model. Close other applications or choose a smaller Whisper model."
        )
    }
    Ok(())
}

impl Weights {
    pub fn read(path: &Path, p: &Progress) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut r = BufReader::new(file);
        let dims = Dimensions::read(&mut r)?;
        if u32le(&mut r)? != dims.bins || u32le(&mut r)? != 201 {
            candle_core::bail!("Invalid Whisper mel filter dimensions.")
        }
        let mut filters = vec![0f32; dims.bins * 201];
        r.read_exact(bytemuck::cast_slice_mut(&mut filters))?;
        if !filters.iter().all(|v| v.is_finite() && *v >= 0.) {
            candle_core::bail!("Damaged speech frequency filters.")
        }
        let count = u32le(&mut r)?;
        if !(50_256..=dims.vocab).contains(&count) {
            candle_core::bail!("Invalid Whisper vocabulary.")
        }
        let mut vocab = Vec::with_capacity(count);
        for _ in 0..count {
            let size = u32le(&mut r)?;
            vocab.push(bytes(&mut r, size)?);
        }
        let mut available = dims.elements();
        check_memory(available * 4 + 512 * 1024 * 1024)?;
        let mut tensors = HashMap::new();
        loop {
            let pos = r.stream_position()?;
            if pos == len {
                break;
            }
            p.update("Loading speech model", 0.1 * pos as f32 / len as f32)
                .map_err(Error::msg)?;
            let rank = u32le(&mut r)?;
            let name_len = u32le(&mut r)?;
            let dtype = dtype(u32le(&mut r)?)?;
            if !(1..=3).contains(&rank) || !(1..=128).contains(&name_len) || tensors.len() >= 1600 {
                candle_core::bail!("Invalid speech model tensor header.")
            }
            let mut shape = Vec::with_capacity(rank);
            let mut count = 1usize;
            for _ in 0..rank {
                let n = u32le(&mut r)?;
                count = count
                    .checked_mul(n)
                    .filter(|&n| n > 0 && n <= dims.vocab * dims.width)
                    .ok_or_else(|| Error::msg("Invalid speech model tensor dimensions."))?;
                shape.push(n);
            }
            let block = dtype.block_size();
            if !shape[0].is_multiple_of(block) || count > available {
                candle_core::bail!("Invalid speech model weight size.")
            }
            available -= count;
            shape.reverse();
            let name = String::from_utf8(bytes(&mut r, name_len)?).map_err(Error::msg)?;
            let size = count / block * dtype.type_size();
            if size as u64 > len.saturating_sub(r.stream_position()?) || tensors.contains_key(&name)
            {
                candle_core::bail!("Truncated or duplicate Whisper weight.")
            }
            // Some blocks are not a whole number of words. Align the backing
            // storage for all GGML types and expose exactly the bytes read.
            let mut words = vec![0_u64; size.div_ceil(8)];
            let raw = &mut bytemuck::cast_slice_mut(&mut words)[..size];
            r.read_exact(raw)?;
            let tensor =
                qtensor_from_ggml(dtype, raw, shape, &Device::Cpu)?.dequantize(&Device::Cpu)?;
            tensors.insert(name, tensor);
        }
        Ok(Self {
            dims,
            filters,
            vocab,
            tensors,
        })
    }

    pub fn take(&mut self, name: &str, expected: &[usize]) -> Result<Tensor> {
        let t = self
            .tensors
            .remove(name)
            .ok_or_else(|| Error::msg(format!("Missing Whisper weight {name}.")))?;
        if t.dims() == expected {
            return Ok(t);
        }
        // The converter writes Conv1d bias vectors as column matrices.
        if name.starts_with("encoder.conv")
            && name.ends_with(".bias")
            && expected.len() == 1
            && t.dims() == [expected[0], 1]
        {
            return t.flatten_all();
        }
        candle_core::bail!("Wrong shape for Whisper weight {name}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_corrupt_shapes_before_allocating() {
        let mut h = [
            0x67676d6c_u32,
            51865,
            1500,
            768,
            12,
            12,
            448,
            768,
            12,
            12,
            80,
            1,
        ];
        assert!(Dimensions::read(&mut bytemuck::cast_slice(&h)).is_ok());
        for i in 0..11 {
            let previous = h[i];
            h[i] = u32::MAX;
            assert!(Dimensions::read(&mut bytemuck::cast_slice(&h)).is_err());
            h[i] = previous;
        }
        assert!(dtype(999).is_err());
    }
}
