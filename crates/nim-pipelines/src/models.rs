use nim_ai::resources::Repository;

pub(crate) async fn assert(
    services: &nim_state::Services<'_>,
    model_ref: &nim_ai::models::ModelRef,
) -> nim_error::Result<nim_state::Model> {
    let model = nim_models::load(model_ref).await?;
    let config = model.config().cloned();
    let source = match model_ref {
        nim_ai::models::ModelRef::Hub(id) => {
            let repo = nim_ai::clients::hf::HuggingFaceRepository::new(id)?;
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
        nim_ai::models::ModelRef::Resource(resource) => nim_state::ModelSource::Local(nim_state::LocalModelSource::Path {
            uri: resource.uri.to_string(),
            format: resource.format.to_string(),
            path: resource.path.clone(),
            size: resource.size,
        }),
    };

    let model = services
        .models()
        .upsert(nim_state::ModelCreate {
            ty: config.as_ref().map(|c| c.model_type.to_string()).unwrap_or("??".into()),
            name: model_ref.to_string(),
            source,
            tasks: Default::default(),
            architectures: config
                .map(|v| v.architectures.iter().map(ToString::to_string).collect::<Vec<_>>())
                .unwrap_or_default(),
        })
        .await?;

    Ok(model)
}
