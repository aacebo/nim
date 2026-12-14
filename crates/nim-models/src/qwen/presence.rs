use std::collections::{HashSet, VecDeque};

use candle_core::{Device, Tensor};
use tokenizers::Tokenizer;

pub struct Presence {
    penalty: f32,
    history: VecDeque<u32>,
    special: HashSet<u32>,
    mode: Mode,
    tag: String,
    pending: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Answer,
    Thinking,
    Tool,
}

impl Presence {
    pub fn new(penalty: f64, tokenizer: &Tokenizer) -> Self {
        Self {
            penalty: penalty as f32,
            history: VecDeque::new(),
            special: tokenizer
                .get_added_tokens_decoder()
                .into_iter()
                .filter_map(|(id, token)| token.special.then_some(id))
                .collect(),
            mode: Mode::Answer,
            tag: String::new(),
            pending: Vec::new(),
        }
    }

    pub fn apply(&self, logits: &Tensor) -> nim_error::Result<Tensor> {
        if self.mode != Mode::Answer || !self.tag.is_empty() || self.history.is_empty() {
            return Ok(logits.clone());
        }

        let mut values = logits.to_device(&Device::Cpu)?.to_vec1::<f32>()?;

        for id in self.history.iter().copied().collect::<HashSet<_>>() {
            if let Some(value) = values.get_mut(id as usize) {
                *value -= self.penalty;
            }
        }

        Ok(Tensor::from_vec(values, logits.dim(0)?, &Device::Cpu)?)
    }

    pub fn observe(&mut self, tokenizer: &Tokenizer, id: u32) -> nim_error::Result<()> {
        let text = tokenizer.decode(&[id], false).map_err(nim_error::Diagnostic::message)?;
        let special = self.special.contains(&id);
        let mut answer = false;
        let mut control = false;
        let mut recorded = false;
        let mut pending_added = false;

        for ch in text.chars() {
            if self.tag.is_empty() && ch != '<' {
                answer |= self.mode == Mode::Answer;
                continue;
            }

            self.tag.push(ch);

            if self.mode == Mode::Answer && !special && !pending_added {
                self.pending.push(id);
                pending_added = true;
            }

            let tags: &[&str] = match self.mode {
                Mode::Answer => &["<think>", "<tool_call>", "</think>", "</tool_call>"],
                Mode::Thinking => &["</think>"],
                Mode::Tool => &["</tool_call>"],
            };

            if let Some(tag) = tags.iter().find(|tag| **tag == self.tag) {
                self.mode = match *tag {
                    "<think>" => Mode::Thinking,
                    "<tool_call>" => Mode::Tool,
                    _ => Mode::Answer,
                };
                self.tag.clear();
                self.pending.clear();
                pending_added = false;
                control = true;
            } else if !tags.iter().any(|tag| tag.starts_with(&self.tag)) {
                if self.mode == Mode::Answer {
                    let pending = std::mem::take(&mut self.pending);
                    let last = pending.len().saturating_sub(1);

                    for (index, pending) in pending.into_iter().enumerate() {
                        self.push(pending);
                        recorded |= pending_added && index == last;
                    }

                    pending_added = false;
                }

                self.tag.clear();

                if self.mode != Mode::Answer && ch == '<' {
                    self.tag.push(ch);
                }
            }
        }

        if answer && !special && !control && !recorded && !pending_added {
            self.push(id);
        }

        Ok(())
    }

    fn push(&mut self, id: u32) {
        self.history.push_back(id);

        if self.history.len() > 64 {
            self.history.pop_front();
        }
    }
}
