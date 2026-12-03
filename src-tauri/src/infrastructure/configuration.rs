use thiserror::Error;

use crate::domain::ProjectConfiguration;

#[derive(Debug, Error)]
pub enum ConfigurationCodecError {
    #[error("Invalid YAML project configuration: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
}

pub fn from_yaml(input: &str) -> Result<ProjectConfiguration, ConfigurationCodecError> {
    serde_yaml_ng::from_str(input).map_err(Into::into)
}

pub fn to_yaml(configuration: &ProjectConfiguration) -> Result<String, ConfigurationCodecError> {
    serde_yaml_ng::to_string(configuration).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::{
        AdapterKind, CommandSpec, EnvironmentValue, Project, ProjectId, Service, ServiceId,
    };

    fn configuration() -> ProjectConfiguration {
        let service = Service::new(
            ServiceId::new("api").expect("service ID should be valid"),
            "API",
            AdapterKind::NativeProcess,
            CommandSpec::new("node", vec!["server.js".to_owned()])
                .expect("command should be valid"),
            None,
            BTreeMap::from([(
                "API_TOKEN".to_owned(),
                EnvironmentValue::SecretRef(
                    crate::domain::SecretReference::new("api-token")
                        .expect("secret reference should be valid"),
                ),
            )]),
            true,
            vec![],
        )
        .expect("service should be valid");
        ProjectConfiguration::new(
            Project::new(
                ProjectId::new("project-1").expect("project ID should be valid"),
                "Example",
                "C:/projects/example",
                vec![service],
            )
            .expect("project should be valid"),
        )
    }

    #[test]
    fn yaml_round_trip_preserves_typed_configuration() {
        let original = configuration();
        let encoded = to_yaml(&original).expect("configuration should serialize");
        let decoded = from_yaml(&encoded).expect("configuration should deserialize");

        assert_eq!(decoded, original);
        assert!(encoded.contains("schema_version: 1"));
        assert!(encoded.contains("secret_ref"));
    }

    #[test]
    fn yaml_rejects_unknown_fields_and_unsupported_versions() {
        let unknown = "schema_version: 1\nproject: {}\nunexpected: true\n";
        assert!(from_yaml(unknown).is_err());

        let unsupported = to_yaml(&configuration())
            .expect("configuration should serialize")
            .replacen("schema_version: 1", "schema_version: 2", 1);
        let error = from_yaml(&unsupported).expect_err("unsupported version must fail");
        assert!(
            error
                .to_string()
                .contains("Unsupported configuration schema version")
        );
    }
}
