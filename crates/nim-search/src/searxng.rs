use crate::{Query, QueryResponse, Search};

#[derive(Clone)]
pub struct SearXNG {
    client: reqwest::Client,
    endpoint: reqwest::Url,
}

impl SearXNG {
    pub fn new(base_url: impl AsRef<str>) -> nim_error::Result<Self> {
        let mut endpoint = reqwest::Url::parse(base_url.as_ref())?;

        if !matches!(endpoint.scheme(), "http" | "https") {
            return Err(nim_error::Diagnostic::message("SearXNG URL must use HTTP or HTTPS"));
        }

        let path = format!("{}/search", endpoint.path().trim_end_matches('/'));
        endpoint.set_path(&path);
        endpoint.set_query(None);
        endpoint.set_fragment(None);

        Ok(Self {
            client: reqwest::Client::new(),
            endpoint,
        })
    }
}

impl Search for SearXNG {
    fn search<'a>(&'a self, q: Query) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<QueryResponse>> + Send + 'a>> {
        Box::pin(async move {
            let mut endpoint = self.endpoint.clone();

            {
                let mut params = endpoint.query_pairs_mut();
                params.append_pair("q", &q.q);
                params.append_pair("format", "json");

                if !q.categories.is_empty() {
                    let categories: Vec<String> = serde_json::from_value(serde_json::to_value(&q.categories)?)?;
                    params.append_pair("categories", &categories.join(","));
                }

                if let Some(value) = &q.language {
                    params.append_pair("language", value);
                }

                if q.pageno > 0 {
                    params.append_pair("pageno", &q.pageno.to_string());
                }

                if let Some(value) = q.time_range {
                    let value: String = serde_json::from_value(serde_json::to_value(value)?)?;
                    params.append_pair("time_range", &value);
                }

                params.append_pair("safesearch", &u8::from(q.safesearch).to_string());
            }

            let response = self.client.get(endpoint).send().await?.error_for_status()?.bytes().await?;
            Ok(serde_json::from_slice(&response)?)
        })
    }
}
