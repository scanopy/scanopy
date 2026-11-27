//! Comparison of container image references, as [`Pattern::ContainerImage`] needs it.
//!
//! [`Pattern::ContainerImage`]: crate::server::services::r#impl::patterns::Pattern::ContainerImage

use oci_spec::distribution::Reference;

/// Whether the image a container runtime reported is the repository a definition names, whatever
/// tag or digest it was pulled at.
///
/// Both sides are parsed with the distribution reference grammar, so the Docker Hub defaults apply
/// to each: `glanceapp/glance`, `docker.io/glanceapp/glance` and `index.docker.io/glanceapp/glance`
/// are one repository, and `nginx` is `docker.io/library/nginx`. Any other registry stays part of
/// the identity, so `ghcr.io/foo/bar` is not `foo/bar`.
///
/// A container whose image lost its tag is reported by image ID (`sha256:…`). The grammar would
/// read that as a repository named `sha256`, so it is refused here: an ID names no repository.
pub fn same_repository(reported: &str, expected: &str) -> bool {
    if is_image_id(reported) {
        return false;
    }
    match (reported.parse::<Reference>(), expected.parse::<Reference>()) {
        (Ok(reported), Ok(expected)) => {
            reported.registry() == expected.registry()
                && reported.repository() == expected.repository()
        }
        _ => false,
    }
}

/// Whether a definition's expected image is written as a bare repository: it parses, and carries
/// neither a tag nor a digest that [`same_repository`] would silently ignore.
pub fn is_bare_repository(expected: &str) -> bool {
    !is_image_id(expected)
        && !expected.contains('@')
        && expected
            .rsplit('/')
            .next()
            .is_some_and(|last| !last.contains(':'))
        && expected.parse::<Reference>().is_ok()
}

fn is_image_id(reference: &str) -> bool {
    reference.starts_with("sha256:")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn tag_and_digest_do_not_change_the_repository() {
        for reported in [
            "glanceapp/glance".to_string(),
            "glanceapp/glance:v0.7.4".to_string(),
            format!("glanceapp/glance@{DIGEST}"),
            format!("glanceapp/glance:latest@{DIGEST}"),
        ] {
            assert!(
                same_repository(&reported, "glanceapp/glance"),
                "{reported} should be glanceapp/glance"
            );
        }
    }

    #[test]
    fn docker_hub_forms_compare_equal() {
        assert!(same_repository(
            "docker.io/glanceapp/glance:v0.7",
            "glanceapp/glance"
        ));
        assert!(same_repository(
            "index.docker.io/glanceapp/glance",
            "glanceapp/glance"
        ));
        assert!(same_repository("nginx:1.27", "docker.io/library/nginx"));
        assert!(same_repository("docker.io/library/nginx", "nginx"));
    }

    #[test]
    fn other_registries_stay_part_of_the_identity() {
        assert!(same_repository(
            "ghcr.io/dictionarry-hub/profilarr:develop",
            "ghcr.io/dictionarry-hub/profilarr"
        ));
        assert!(!same_repository(
            "ghcr.io/zoeyvid/npmplus",
            "zoeyvid/npmplus"
        ));
        assert!(same_repository(
            "localhost:5000/team/app:1",
            "localhost:5000/team/app"
        ));
        assert!(!same_repository("localhost:5000/team/app", "team/app"));
    }

    #[test]
    fn a_repository_is_not_matched_by_its_prefix() {
        assert!(!same_repository(
            "ghcr.io/dictionarry-hub/profilarr-parser:develop",
            "ghcr.io/dictionarry-hub/profilarr"
        ));
        assert!(!same_repository(
            "ghcr.io/dictionarry-hub/profilarr",
            "ghcr.io/dictionarry-hub/profilarr-parser"
        ));
    }

    #[test]
    fn an_image_id_names_no_repository() {
        assert!(!same_repository(DIGEST, "sha256"));
        assert!(!same_repository(DIGEST, "glanceapp/glance"));
        assert!(!same_repository("", "glanceapp/glance"));
    }

    #[test]
    fn only_a_bare_repository_is_a_valid_expectation() {
        assert!(is_bare_repository("glanceapp/glance"));
        assert!(is_bare_repository("localhost:5000/team/app"));
        assert!(!is_bare_repository("glanceapp/glance:latest"));
        assert!(!is_bare_repository(&format!("glanceapp/glance@{DIGEST}")));
        assert!(!is_bare_repository("Glanceapp/Glance"));
    }
}
