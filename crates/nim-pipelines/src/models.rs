#[cfg(feature = "hf")]
use nim_ai::resources::DataSource;

pub(crate) async fn assert(
    services: &nim_state::Services<'_>,
    id: &nim_ai::models::ModelId,
) -> nim_error::Result<nim_state::Model> {
    let model = nim_models::load(id).await?;
    let config = model.config().cloned();
    let source = match id {
        nim_ai::models::ModelId::Id { .. } => {
            #[cfg(feature = "hf")]
            {
                let repo = nim_io::DefaultDataSource.load(id).await?;
                let resource = repo.resolve(std::path::Path::new("")).await?;

                nim_state::ModelSource::Local(nim_state::LocalModelSource::Hub {
                    id: id.to_string(),
                    resource: Some(nim_state::ModelResource {
                        uri: resource.uri.to_string(),
                        format: resource.format.to_string(),
                        path: resource.path,
                        size: resource.size,
                    }),
                })
            }

            #[cfg(not(feature = "hf"))]
            {
                return Err(nim_error::Diagnostic::message("Hugging Face support is disabled"));
            }
        }
        nim_ai::models::ModelId::Uri { uri } => {
            let resource = nim_ai::resources::Resource::new(uri.clone());

            nim_state::ModelSource::Local(nim_state::LocalModelSource::Path {
                uri: resource.uri.to_string(),
                format: resource.format.to_string(),
                path: resource.path.clone(),
                size: resource.size,
            })
        }
    };

    let model = services
        .models()
        .upsert(nim_state::ModelCreate {
            ty: config.as_ref().map(|c| c.model_type.to_string()).unwrap_or("??".into()),
            name: id.to_string(),
            source,
            tasks: Default::default(),
            architectures: config
                .map(|v| v.architectures.iter().map(ToString::to_string).collect::<Vec<_>>())
                .unwrap_or_default(),
        })
        .await?;

    Ok(model)
}
