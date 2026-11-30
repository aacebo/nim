use std::sync::Arc;

use llguidance::{
    Matcher, ParserFactory,
    api::TopLevelGrammar,
    toktrie::{ApproximateTokEnv, InferenceCapabilities, TokEnv, TokRxInfo, TokTrie},
};

pub struct WidgetConstraint {
    matcher: Matcher,
    validator: jsonschema::Validator,
}

impl WidgetConstraint {
    pub fn new(tokenizer: &tokenizers::Tokenizer, stops: &[u32]) -> nim_error::Result<Self> {
        let schema = nim_chat::widgets::schema()?;
        let validator = jsonschema::validator_for(&schema)
            .map_err(|error| nim_error::Diagnostic::message(format!("unable to compile widget schema: {error}")))?;
        let mut grammar_schema = schema;
        normalize(&mut grammar_schema);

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
                "invalid Qwen3 tokenizer vocabulary for widget constraints",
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
            .map_err(|error| nim_error::Diagnostic::message(format!("unable to initialize widget constraints: {error}")))?;
        let grammar = format!(
            concat!(
                "start: (TEXT | angle)* PARTIAL?\n",
                "angle: OTHER | widget | PARTIAL angle\n",
                "TEXT: /[^<]+/\n",
                "OTHER: /<(?:[^<w]|w[^<i]|wi[^<d]|wid[^<g]|widg[^<e]|widge[^<t]|widget[^<>])/\n",
                "PARTIAL: /<(?:w(?:i(?:d(?:g(?:e(?:t)?)?)?)?)?)?/\n",
                "widget: \"<widget>\" %json {} \"</widget>\""
            ),
            grammar_schema
        );
        let parser = factory
            .create_parser(TopLevelGrammar::from_lark(grammar))
            .map_err(|error| nim_error::Diagnostic::message(format!("unable to compile widget grammar: {error}")))?;
        let mut matcher = Matcher::new(Ok(parser));
        matcher.compute_mask().map_err(nim_error::Diagnostic::message)?;

        Ok(Self { matcher, validator })
    }

    pub fn mask(&mut self) -> nim_error::Result<llguidance::toktrie::SimpleVob> {
        let mask = self.matcher.compute_mask_or_eos().map_err(nim_error::Diagnostic::message)?;

        if mask.num_set() == 0 {
            return Err(nim_error::Diagnostic::message(
                "widget constraints produced an empty token mask",
            ));
        }

        Ok(mask)
    }

    pub fn consume(&mut self, token: u32) -> nim_error::Result<()> {
        self.matcher.consume_token(token).map_err(nim_error::Diagnostic::message)
    }

    pub fn validate(&self, mut text: &str) -> nim_error::Result<()> {
        while let Some(index) = text.find("<widget>") {
            text = text[index + "<widget>".len()..].trim_start();
            let mut values = serde_json::Deserializer::from_str(text).into_iter::<serde_json::Value>();
            let value = values
                .next()
                .ok_or_else(|| nim_error::Diagnostic::message("incomplete widget output"))?
                .map_err(|error| nim_error::Diagnostic::message(format!("invalid or incomplete widget output: {error}")))?;
            let remaining = text[values.byte_offset()..].trim_start();
            text = remaining
                .strip_prefix("</widget>")
                .ok_or_else(|| nim_error::Diagnostic::message("incomplete widget output"))?;
            self.validator
                .validate(&value)
                .map_err(|error| nim_error::Diagnostic::message(format!("invalid widget output: {error}")))?;
            serde_json::from_value::<nim_chat::widgets::Widget>(value)?;
        }

        Ok(())
    }
}

fn normalize(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            if object
                .get("format")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|format| matches!(format, "uint" | "uint8" | "uint64"))
            {
                object.remove("format");
            }

            for value in object.values_mut() {
                normalize(value);
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                normalize(value);
            }
        }
        _ => {}
    }
}
