//! Pinned catalog of managed external JAR artifacts and their SHA-256 digests.

/// Metadata and pinned digest for a managed external tool JAR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedJar {
    pub name: &'static str,
    pub file_name: &'static str,
    pub env_key: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
}

/// Pinned Checkstyle JAR artifact.
pub const CHECKSTYLE_JAR: ManagedJar = ManagedJar {
    name: "checkstyle",
    file_name: "checkstyle-14.4.0-all.jar",
    env_key: "CHECKSTYLE_JAR",
    url: "https://github.com/checkstyle/checkstyle/releases/download/checkstyle-14.4.0/checkstyle-14.4.0-all.jar",
    sha256: "c0a521e54eabd1ece4ff7bd84cf231b012615745ed3aa4fb27ab0ca73097250c",
};

/// Pinned `google-java-format` JAR artifact.
pub const GOOGLE_JAVA_FORMAT_JAR: ManagedJar = ManagedJar {
    name: "google-java-format",
    file_name: "google-java-format-2.0.0-all-deps.jar",
    env_key: "GOOGLE_JAVA_FORMAT_JAR",
    url: "https://repo1.maven.org/maven2/com/google/googlejavaformat/google-java-format/2.0.0/google-java-format-2.0.0-all-deps.jar",
    sha256: "c78feb48c549fa7114b7ea11db3b456808f7b371ffe84e6643a44dd2f9588639",
};

/// Pinned Error Prone core JAR artifact.
pub const ERROR_PRONE_CORE_JAR: ManagedJar = ManagedJar {
    name: "error-prone-core",
    file_name: "error_prone_core-2.52.0-with-dependencies.jar",
    env_key: "ERROR_PRONE_CORE_JAR",
    url: "https://repo1.maven.org/maven2/com/google/errorprone/error_prone_core/2.52.0/error_prone_core-2.52.0-with-dependencies.jar",
    sha256: "3efb5a1d65ebcb68dd8dfb228f0c05943a551b5d740455bf166df6e0e302b6bb",
};

/// Pinned `dataflow-errorprone` JAR artifact.
pub const DATAFLOW_ERRORPRONE_JAR: ManagedJar = ManagedJar {
    name: "dataflow-errorprone",
    file_name: "dataflow-errorprone-3.41.0-eisop1.jar",
    env_key: "DATAFLOW_ERRORPRONE_JAR",
    url: "https://repo1.maven.org/maven2/io/github/eisop/dataflow-errorprone/3.41.0-eisop1/dataflow-errorprone-3.41.0-eisop1.jar",
    sha256: "10434fba4e53f55fa9c76904cde414b918932548c9dfc4e2d634ac05ff7a7d10",
};

/// Pinned PITest JUnit 5 plugin JAR artifact.
pub const PITEST_JUNIT5_JAR: ManagedJar = ManagedJar {
    name: "pitest-junit5-plugin",
    file_name: "pitest-junit5-plugin-1.2.3.jar",
    env_key: "PITEST_JUNIT5_JAR",
    url: "https://repo1.maven.org/maven2/org/pitest/pitest-junit5-plugin/1.2.3/pitest-junit5-plugin-1.2.3.jar",
    sha256: "d3e2fcc8db5fd52c0c4ac2fe0d937e64da3df39b657093a1581b5fd463f9be64",
};

/// Ordered catalog of all managed external JAR artifacts.
pub const MANAGED_JARS: [ManagedJar; 5] = [
    CHECKSTYLE_JAR,
    GOOGLE_JAVA_FORMAT_JAR,
    ERROR_PRONE_CORE_JAR,
    DATAFLOW_ERRORPRONE_JAR,
    PITEST_JUNIT5_JAR,
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        CHECKSTYLE_JAR, DATAFLOW_ERRORPRONE_JAR, ERROR_PRONE_CORE_JAR, GOOGLE_JAVA_FORMAT_JAR,
        MANAGED_JARS, PITEST_JUNIT5_JAR,
    };

    #[test]
    fn tool_catalog_pins_five_managed_jars_with_sha256() {
        assert_eq!(MANAGED_JARS.len(), 5);
        let names: BTreeSet<&str> = MANAGED_JARS.iter().map(|jar| jar.file_name).collect();
        let env_keys: BTreeSet<&str> = MANAGED_JARS.iter().map(|jar| jar.env_key).collect();
        assert_eq!(names.len(), 5);
        assert_eq!(env_keys.len(), 5);
        for jar in MANAGED_JARS {
            assert!(jar.url.starts_with("https://"));
            assert_eq!(jar.sha256.len(), 64);
            assert!(jar.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        assert_pinned_digests();
    }

    const EXPECTED_DIGESTS: [(super::ManagedJar, &str); 5] = [
        (
            CHECKSTYLE_JAR,
            "c0a521e54eabd1ece4ff7bd84cf231b012615745ed3aa4fb27ab0ca73097250c",
        ),
        (
            GOOGLE_JAVA_FORMAT_JAR,
            "c78feb48c549fa7114b7ea11db3b456808f7b371ffe84e6643a44dd2f9588639",
        ),
        (
            ERROR_PRONE_CORE_JAR,
            "3efb5a1d65ebcb68dd8dfb228f0c05943a551b5d740455bf166df6e0e302b6bb",
        ),
        (
            DATAFLOW_ERRORPRONE_JAR,
            "10434fba4e53f55fa9c76904cde414b918932548c9dfc4e2d634ac05ff7a7d10",
        ),
        (
            PITEST_JUNIT5_JAR,
            "d3e2fcc8db5fd52c0c4ac2fe0d937e64da3df39b657093a1581b5fd463f9be64",
        ),
    ];

    fn assert_pinned_digests() {
        for (jar, digest) in EXPECTED_DIGESTS {
            assert_eq!(jar.sha256, digest);
        }
    }
}
