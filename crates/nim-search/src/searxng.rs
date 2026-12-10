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

                if let Some(value) = &q.categories {
                    params.append_pair("categories", value);
                }

                if let Some(value) = &q.engines {
                    params.append_pair("engines", value);
                }

                if let Some(value) = &q.language {
                    params.append_pair("language", value);
                }

                if let Some(value) = q.pageno {
                    params.append_pair("pageno", &value.to_string());
                }

                if let Some(value) = &q.time_range {
                    params.append_pair("time_range", value);
                }

                if let Some(value) = q.safesearch {
                    params.append_pair("safesearch", &value.to_string());
                }

                if let Some(value) = &q.theme {
                    params.append_pair("theme", value);
                }
            }

            let response = self.client.get(endpoint).send().await?.error_for_status()?.bytes().await?;
            Ok(serde_json::from_slice(&response)?)
        })
    }
}
