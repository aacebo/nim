use std::sync::Arc;

use llguidance::{
    Matcher, ParserFactory,
    api::TopLevelGrammar,
    toktrie::{ApproximateTokEnv, InferenceCapabilities, TokEnv, TokRxInfo, TokTrie},
};

pub struct ToolConstraint {
    matcher: Matcher,
}

impl ToolConstraint {
    pub fn new(tokenizer: &tokenizers::Tokenizer, stops: &[u32]) -> nim_error::Result<Self> {
        let tokenizer_json = tokenizer.to_string(false).map_err(nim_error::Diagnostic::message)?;
        let tokenizer_json = serde_json::from_str(&tokenizer_json)?;
        let tokens = llguidance::token_bytes_from_tokenizer_json(&tokenizer_json)
            .map_err(|error| nim_error::Diagnostic::message(format!("invalid Qwen3 tokenizer mapping: {error}")))?;

        if tokens.len() != tokenizer.get_vocab_size(true)
            || tokenizer
                .get_vocab(true)
                .values()
                .any(|id| tokens.get(*id as usize).is_none_or(Vec::is_empty))
            || stops.iter().any(|id| *id as usize >= tokens.len())
        {
            return Err(nim_error::Diagnostic::message(
                "invalid Qwen3 tokenizer vocabulary for tool constraints",
            ));
        }

        let info = TokRxInfo::new(tokens.len() as u32, stops[0]);
        let trie = TokTrie::from(&info, &tokens).with_eos_tokens(stops);
        let env: TokEnv = Arc::new(ApproximateTokEnv::new(trie));
        let capabilities = InferenceCapabilities {
            ff_tokens: false,
            backtrack: false,
            conditional_ff_tokens: false,
            fork: false,
        };
        let factory = ParserFactory::new(&env, capabilities, &[])
            .map_err(|error| nim_error::Diagnostic::message(format!("unable to initialize tool constraints: {error}")))?;
        let schema = serde_json::json!({
            "type": "object",
            "properties": { "name": { "type": "string" }, "arguments": { "type": "object" } },
            "required": ["name", "arguments"],
            "additionalProperties": false
        });
        let grammar = format!(
            concat!(
                "start: (TEXT | angle)* PARTIAL?\n",
                "angle: OTHER | call | PARTIAL angle\n",
                "TEXT: /[^<]+/\n",
                "OTHER: /<(?:[^<t]|t[^<o]|to[^<o]|too[^<l]|tool[^<_]|tool_[^<c]|tool_c[^<a]|tool_ca[^<l]|tool_cal[^<l]|tool_call[^<>])/\n",
                "PARTIAL: /<(?:t|to|too|tool|tool_|tool_c|tool_ca|tool_cal|tool_call)?/\n",
                "call: \"<tool_call>\" %json {} \"</tool_call>\""
            ),
            schema
        );
        let parser = factory
            .create_parser(TopLevelGrammar::from_lark(grammar))
            .map_err(|error| nim_error::Diagnostic::message(format!("unable to compile tool grammar: {error}")))?;
        let mut matcher = Matcher::new(Ok(parser));
        matcher.compute_mask().map_err(nim_error::Diagnostic::message)?;

        Ok(Self { matcher })
    }

    pub fn mask(&mut self) -> nim_error::Result<llguidance::toktrie::SimpleVob> {
        let mask = self.matcher.compute_mask_or_eos().map_err(nim_error::Diagnostic::message)?;

        if mask.num_set() == 0 {
            return Err(nim_error::Diagnostic::message(
                "tool constraints produced an empty token mask",
            ));
        }

        Ok(mask)
    }

    pub fn consume(&mut self, token: u32) -> nim_error::Result<()> {
        self.matcher.consume_token(token).map_err(nim_error::Diagnostic::message)
    }
}
