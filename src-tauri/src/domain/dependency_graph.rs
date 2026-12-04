use std::collections::{HashMap, VecDeque};

use super::{DomainError, Service, ServiceId};

#[derive(Clone, Debug)]
pub struct DependencyGraph {
    dependencies: HashMap<ServiceId, Vec<ServiceId>>,
    topological_order: Vec<ServiceId>,
}

impl DependencyGraph {
    pub fn new(services: &[Service]) -> Result<Self, DomainError> {
        let mut indices = HashMap::with_capacity(services.len());

        for (index, service) in services.iter().enumerate() {
            service.validate()?;
            if indices.insert(service.id(), index).is_some() {
                return Err(DomainError::DuplicateServiceId(
                    service.id().as_str().to_owned(),
                ));
            }
        }

        let mut remaining = vec![0; services.len()];
        let mut dependents = vec![Vec::new(); services.len()];

        for (index, service) in services.iter().enumerate() {
            remaining[index] = service.dependencies().len();

            for dependency in service.dependencies() {
                let dependency_index = indices.get(dependency).copied().ok_or_else(|| {
                    DomainError::UnknownDependency {
                        service_id: service.id().as_str().to_owned(),
                        dependency_id: dependency.as_str().to_owned(),
                    }
                })?;

                dependents[dependency_index].push(index);
            }
        }

        let mut ready: VecDeque<usize> = remaining
            .iter()
            .enumerate()
            .filter_map(|(index, count)| (*count == 0).then_some(index))
            .collect();
        let mut topological_order = Vec::with_capacity(services.len());

        while let Some(index) = ready.pop_front() {
            topological_order.push(services[index].id().clone());

            for &dependent in &dependents[index] {
                remaining[dependent] -= 1;
                if remaining[dependent] == 0 {
                    ready.push_back(dependent);
                }
            }
        }

        if topological_order.len() != services.len() {
            return Err(DomainError::DependencyCycle);
        }

        Ok(Self {
            dependencies: services
                .iter()
                .map(|service| (service.id().clone(), service.dependencies().to_vec()))
                .collect(),
            topological_order,
        })
    }

    pub fn dependencies(&self, service_id: &ServiceId) -> Option<&[ServiceId]> {
        self.dependencies.get(service_id).map(Vec::as_slice)
    }

    pub fn topological_order(&self) -> &[ServiceId] {
        &self.topological_order
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::{AdapterKind, CommandSpec};

    fn service(id: &str, dependencies: &[&str]) -> Service {
        Service::new(
            ServiceId::new(id).expect("service ID should be valid"),
            id,
            AdapterKind::NativeProcess,
            CommandSpec::new("app", Vec::new()).expect("command should be valid"),
            None,
            BTreeMap::new(),
            true,
            dependencies
                .iter()
                .map(|id| ServiceId::new(*id).expect("dependency ID should be valid"))
                .collect(),
        )
        .expect("service should be valid")
    }

    #[test]
    fn orders_shared_dependencies_before_dependents() {
        let services = vec![
            service("web", &["worker", "api"]),
            service("worker", &["database"]),
            service("api", &["database"]),
            service("database", &[]),
        ];
        let graph = DependencyGraph::new(&services).expect("graph should be valid");

        assert_eq!(
            graph
                .topological_order()
                .iter()
                .map(ServiceId::as_str)
                .collect::<Vec<_>>(),
            vec!["database", "worker", "api", "web"]
        );
        assert_eq!(
            graph.dependencies(services[0].id()),
            Some(services[0].dependencies())
        );
        assert_eq!(
            graph.dependencies(&ServiceId::new("missing").expect("ID should be valid")),
            None
        );
    }

    #[test]
    fn accepts_empty_and_independent_graphs() {
        assert!(
            DependencyGraph::new(&[])
                .expect("empty graph should be valid")
                .topological_order()
                .is_empty()
        );

        let services = vec![service("worker", &[]), service("api", &[])];
        let graph = DependencyGraph::new(&services).expect("graph should be valid");

        assert_eq!(
            graph.topological_order(),
            &[services[0].id().clone(), services[1].id().clone()]
        );
    }

    #[test]
    fn rejects_unknown_dependencies() {
        let error = DependencyGraph::new(&[service("api", &["missing"])])
            .expect_err("unknown dependency must be rejected");

        assert_eq!(
            error,
            DomainError::UnknownDependency {
                service_id: "api".to_owned(),
                dependency_id: "missing".to_owned(),
            }
        );
    }

    #[test]
    fn rejects_duplicate_service_ids() {
        let error = DependencyGraph::new(&[service("api", &[]), service("api", &[])])
            .expect_err("duplicate IDs must be rejected");

        assert_eq!(error, DomainError::DuplicateServiceId("api".to_owned()));
    }

    #[test]
    fn rejects_cycles_in_disconnected_components() {
        let error = DependencyGraph::new(&[
            service("independent", &[]),
            service("api", &["worker"]),
            service("worker", &["scheduler"]),
            service("scheduler", &["api"]),
        ])
        .expect_err("dependency cycle must be rejected");

        assert_eq!(error, DomainError::DependencyCycle);
    }

    #[test]
    fn handles_long_dependency_chains_without_recursion() {
        let mut services = vec![service("0", &[])];
        for index in 1..10_000 {
            services.push(service(&index.to_string(), &[&(index - 1).to_string()]));
        }
        services.reverse();

        let graph = DependencyGraph::new(&services).expect("chain should be valid");

        assert_eq!(graph.topological_order().len(), 10_000);
        assert_eq!(
            graph.topological_order().first().map(ServiceId::as_str),
            Some("0")
        );
        assert_eq!(
            graph.topological_order().last().map(ServiceId::as_str),
            Some("9999")
        );
    }
}
