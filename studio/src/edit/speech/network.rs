//! Whisper encoder and incremental text decoder. Keep attention keys and
//! values for just this 30 s audio window and expose alignment probabilities
//! alongside next-token scores so word times do not depend on a CLI or JSON.
use super::{
    Progress,
    weights::{Dimensions, Weights},
};
use candle_core::{Error, Module, Result, Tensor};
use candle_nn::{Conv1d, Conv1dConfig, LayerNorm, Linear, ops::softmax_last_dim};

type Kv = (Tensor, Tensor);
struct Attention {
    norm: LayerNorm,
    query: Linear,
    key: Linear,
    value: Linear,
    out: Linear,
}
struct Block {
    attention: Attention,
    cross: Option<Attention>,
    norm: LayerNorm,
    up: Linear,
    down: Linear,
}

pub(super) struct Network {
    dims: Dimensions,
    first: Conv1d,
    second: Conv1d,
    audio_position: Tensor,
    encoder: Vec<Block>,
    encoded_norm: LayerNorm,
    embedding: Tensor,
    text_position: Tensor,
    decoder: Vec<Block>,
    final_norm: LayerNorm,
}

struct State {
    history: Option<Kv>,
    audio: Kv,
}

pub(super) struct Decoder<'a> {
    model: &'a Network,
    cache: Vec<State>,
    position: usize,
}

fn norm(w: &mut Weights, name: &str) -> Result<LayerNorm> {
    let n = w.dims.width;
    Ok(LayerNorm::new(
        w.take(&format!("{name}.weight"), &[n])?,
        w.take(&format!("{name}.bias"), &[n])?,
        1e-5,
    ))
}
fn linear(w: &mut Weights, name: &str, input: usize, output: usize) -> Result<Linear> {
    let weight = w.take(&format!("{name}.weight"), &[output, input])?;
    let bias = if name.ends_with(".key") {
        None
    } else {
        Some(w.take(&format!("{name}.bias"), &[output])?)
    };
    Ok(Linear::new(weight, bias))
}
fn conv(w: &mut Weights, stride: usize, input: usize) -> Result<Conv1d> {
    let n = w.dims.width;
    Ok(Conv1d::new(
        w.take(&format!("encoder.conv{stride}.weight"), &[n, input, 3])?,
        Some(w.take(&format!("encoder.conv{stride}.bias"), &[n])?),
        Conv1dConfig {
            padding: 1,
            stride,
            ..Default::default()
        },
    ))
}

fn heads(x: Tensor) -> Result<Tensor> {
    let (frames, n) = x.dims2()?;
    x.reshape((frames, n / 64, 64))?
        .transpose(0, 1)?
        .contiguous()
}

impl Attention {
    fn load(w: &mut Weights, name: &str) -> Result<Self> {
        let n = w.dims.width;
        Ok(Self {
            norm: norm(w, &format!("{name}_ln"))?,
            query: linear(w, &format!("{name}.query"), n, n)?,
            key: linear(w, &format!("{name}.key"), n, n)?,
            value: linear(w, &format!("{name}.value"), n, n)?,
            out: linear(w, &format!("{name}.out"), n, n)?,
        })
    }

    fn kv(&self, x: &Tensor) -> Result<Kv> {
        Ok((heads(self.key.forward(x)?)?, heads(self.value.forward(x)?)?))
    }

    // Each head contains 64 values. Divide attention scores by sqrt(64).
    fn apply(&self, normalized: &Tensor, (k, v): &Kv) -> Result<(Tensor, Tensor)> {
        let q = heads(self.query.forward(normalized)?)?.affine(0.125, 0.)?;
        let scores = q.matmul(&k.transpose(1, 2)?)?;
        let weights = softmax_last_dim(&scores)?;
        let product = weights.matmul(v)?.transpose(0, 1)?.flatten_from(1)?;
        Ok((self.out.forward(&product)?, weights))
    }
}

impl Block {
    fn load(w: &mut Weights, name: &str, decoder: bool) -> Result<Self> {
        let n = w.dims.width;
        Ok(Self {
            attention: Attention::load(w, &format!("{name}.attn"))?,
            cross: if decoder {
                Some(Attention::load(w, &format!("{name}.cross_attn"))?)
            } else {
                None
            },
            norm: norm(w, &format!("{name}.mlp_ln"))?,
            up: linear(w, &format!("{name}.mlp.0"), n, n * 4)?,
            down: linear(w, &format!("{name}.mlp.2"), n * 4, n)?,
        })
    }

    fn mlp(&self, x: &Tensor) -> Result<Tensor> {
        let hidden = self.up.forward(&self.norm.forward(x)?)?.gelu()?;
        x + self.down.forward(&hidden)?
    }
}

impl Network {
    pub fn load(w: &mut Weights) -> Result<Self> {
        let dims = w.dims;
        let n = dims.width;
        Ok(Self {
            dims,
            first: conv(w, 1, dims.bins)?,
            second: conv(w, 2, n)?,
            audio_position: w.take("encoder.positional_embedding", &[1500, n])?,
            encoder: (0..dims.encoder)
                .map(|i| Block::load(w, &format!("encoder.blocks.{i}"), false))
                .collect::<Result<_>>()?,
            encoded_norm: norm(w, "encoder.ln_post")?,
            embedding: w.take("decoder.token_embedding.weight", &[dims.vocab, n])?,
            text_position: w.take("decoder.positional_embedding", &[dims.context, n])?,
            decoder: (0..dims.decoder)
                .map(|i| Block::load(w, &format!("decoder.blocks.{i}"), true))
                .collect::<Result<_>>()?,
            final_norm: norm(w, "decoder.ln")?,
        })
    }

    pub fn encode(&self, mel: &Tensor, p: &Progress) -> Result<Decoder<'_>> {
        let first = self.first.forward(mel)?.gelu()?;
        let hidden = self
            .second
            .forward(&first)?
            .gelu()?
            .squeeze(0)?
            .t()?
            .contiguous()?;
        let mut x = (&hidden + &self.audio_position)?;
        for block in &self.encoder {
            p.check().map_err(Error::msg)?;
            let a = &block.attention;
            let nx = a.norm.forward(&x)?;
            let attn = a.apply(&nx, &a.kv(&nx)?)?.0;
            x = block.mlp(&(&x + attn)?)?;
        }
        let audio = self.encoded_norm.forward(&x)?;
        let mut cache = Vec::with_capacity(self.dims.decoder);
        for block in &self.decoder {
            p.check().map_err(Error::msg)?;
            cache.push(State {
                history: None,
                audio: block.cross.as_ref().unwrap().kv(&audio)?,
            });
        }
        Ok(Decoder {
            model: self,
            cache,
            position: 0,
        })
    }
}

impl Decoder<'_> {
    pub fn step(
        &mut self,
        id: usize,
        alignment: &[(usize, usize)],
    ) -> Result<(Vec<f32>, Vec<Vec<f32>>)> {
        let net = self.model;
        let mut x =
            (net.embedding.narrow(0, id, 1)? + net.text_position.narrow(0, self.position, 1)?)?;
        self.position += 1;
        let mut rows = vec![];
        for (i, (block, state)) in net.decoder.iter().zip(&mut self.cache).enumerate() {
            let a = &block.attention;
            let nx = a.norm.forward(&x)?;
            let (k, v) = a.kv(&nx)?;
            let history = if let Some((prev_k, prev_v)) = state.history.take() {
                (Tensor::cat(&[prev_k, k], 1)?, Tensor::cat(&[prev_v, v], 1)?)
            } else {
                (k, v)
            };
            x = (&x + a.apply(&nx, &history)?.0)?;
            state.history = Some(history);
            let cross = block.cross.as_ref().unwrap();
            let (out, weights) = cross.apply(&cross.norm.forward(&x)?, &state.audio)?;
            for &(_, h) in alignment.iter().filter(|(b, _)| *b == i) {
                rows.push(weights.get(h)?.squeeze(0)?.to_vec1::<f32>()?);
            }
            x = block.mlp(&(&x + out)?)?;
        }
        let scores = net.final_norm.forward(&x)?.matmul(&net.embedding.t()?)?;
        Ok((scores.squeeze(0)?.to_vec1::<f32>()?, rows))
    }
}
