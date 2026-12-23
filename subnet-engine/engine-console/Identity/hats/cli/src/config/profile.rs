//! Profiles as data.
//!
//! The old system wrote one zsh file per client that `source`d its parent and
//! relied on a hand-maintained `_profile_reset` unset list. That list was
//! incomplete, so `AWS_PROFILE`, `JIRA_API_TOKEN` and friends leaked from one
//! profile into the next.
//!
//! Here a profile is a struct. Inheritance is a fold over the chain, and the
//! unset list is [`env_keys`](ResolvedProfile::env_keys) unioned across *every*
//! profile. Adding a variable to any profile therefore adds it to the reset set
//! by construction: the leak cannot come back.

use std::collections::BTreeSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

/// Environment variables profiles always owns, whichever profile is active.
pub const ALWAYS_OWNED: &[&str] = &[
    "PROFILES_PROFILE",
    // Nothing sets this since the dev/staging/prod env bundles were removed,
    // but a shell started before that still has it exported.
    "ENV_PROFILE",
    "KUBECONFIG",
    "K9S_CONFIG_DIR",
    "CODER_CONFIG_DIR",
    // `coder config-ssh` writes into the profile's own ssh file, never the
    // managed ~/.ssh/config.
    "CODER_SSH_CONFIG_FILE",
    "AWS_CONFIG_FILE",
    "AWS_SHARED_CREDENTIALS_FILE",
    // Every profile includes its own ~/.gitconfig.d/<profile> through slot 0.
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_KEY_0",
    "GIT_CONFIG_VALUE_0",
    // profiles no longer sets these, but a hand-exported one would select a
    // section inside the next profile's isolated file, so clear them on every
    // switch rather than letting them ride along.
    "AWS_PROFILE",
    "AWS_REGION",
    "AWS_DEFAULT_REGION",
    // profiles sets the URL only from `coder: { url }` and never sets the token,
    // but a hand-exported one would send the next profile's coder commands to the
    // last profile's deployment, logged in as the last profile's user.
    "CODER_URL",
    "CODER_SESSION_TOKEN",
    // The Terraform CLI config (credentials blocks, plugin cache, provider
    // installation) is per-profile when isolated.
    "TF_CLI_CONFIG_FILE",
    // Azure CLI token cache and config are per-profile when isolated.
    "AZURE_CONFIG_DIR",
    // GitHub CLI auth token and config are per-profile when isolated.
    "GH_CONFIG_DIR",
    // The GnuPG keyring, trustdb and agent are per-profile when isolated.
    "GNUPGHOME",
    // The keys the last switch's `envFrom` commands exported. They are not
    // known until the commands run, so the next switch reads this variable to
    // clear them before the static unset list below takes over.
    "PROFILES_ENVFROM_KEYS",
];

/// A value in a profile's `env` map: either a literal or a reference to a
/// secret resolved at emit time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EnvValue {
    Literal(String),
    Secret { secret: String },
}

impl EnvValue {
    pub fn secret_ref(&self) -> Option<&str> {
        match self {
            EnvValue::Secret { secret } => Some(secret),
            EnvValue::Literal(_) => None,
        }
    }
}

/// The command inside a whole-value `$(...)`, or None for an ordinary string.
///
/// Only a value that is nothing but the substitution evaluates; `$(...)`
/// embedded in a longer string stays a literal, and a secret's value is never
/// looked at. The config is the user's own file, so this is them asking for
/// code to run, not injection.
pub fn eval_body(value: &str) -> Option<&str> {
    let body = value.strip_prefix("$(")?.strip_suffix(')')?.trim();
    (!body.is_empty()).then_some(body)
}

/// Git identity for a profile. Every field is optional so a child profile can
/// override the email while inheriting the signing key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentitySpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signing_key: Option<EnvValue>,
}

impl IdentitySpec {
    fn merge(&mut self, child: &IdentitySpec) {
        if child.name.is_some() {
            self.name = child.name.clone();
        }
        if child.email.is_some() {
            self.email = child.email.clone();
        }
        if child.signing_key.is_some() {
            self.signing_key = child.signing_key.clone();
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AwsSpec {
    /// Give this profile its own `~/.aws/config` and `~/.aws/credentials`.
    /// Defaults to true: even the base profile isolates, so a plain terminal never
    /// writes the shared files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl AwsSpec {
    fn merge(&mut self, child: &AwsSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KubeSpec {
    /// Context to select in this profile's own kubeconfig.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Give this profile its own copy of ~/.kube/config. Defaults to true:
    /// even the base profile isolates, so a plain terminal never writes the
    /// shared file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl KubeSpec {
    fn merge(&mut self, child: &KubeSpec) {
        if child.context.is_some() {
            self.context = child.context.clone();
        }
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct K9sSpec {
    /// Give this profile its own k9s config directory, so aliases, plugins,
    /// hotkeys and views can differ per client. Defaults to true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl K9sSpec {
    fn merge(&mut self, child: &K9sSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoderSpec {
    /// The deployment this profile uses, exported as `CODER_URL` so `coder login`
    /// and every other coder command go there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Give this profile its own coder config directory, and with it its own
    /// login. Defaults to true, for the same reason as AWS: `coder login`
    /// rewrites the shared session, and one terminal must not do that to
    /// another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl CoderSpec {
    fn merge(&mut self, child: &CoderSpec) {
        if child.url.is_some() {
            self.url = child.url.clone();
        }
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerraformSpec {
    /// Give this profile its own Terraform CLI config file. Defaults to true:
    /// `terraform login` and `credentials` blocks rewrite shared state, and
    /// one terminal must not do that to another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl TerraformSpec {
    fn merge(&mut self, child: &TerraformSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AzureSpec {
    /// Give this profile its own Azure CLI config directory. Defaults to true:
    /// `az login` rewrites the shared token cache, and one terminal must not
    /// do that to another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl AzureSpec {
    fn merge(&mut self, child: &AzureSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GithubSpec {
    /// Give this profile its own GitHub CLI config directory. Defaults to true:
    /// `gh auth login` rewrites the shared token, and one terminal must not
    /// do that to another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl GithubSpec {
    fn merge(&mut self, child: &GithubSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpgSpec {
    /// Give this profile its own GnuPG home, and with it its own keyring, trustdb
    /// and agent. Defaults to true: one keyring means one set of keys and one
    /// passphrase cache for every terminal on the machine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

impl GpgSpec {
    fn merge(&mut self, child: &GpgSpec) {
        if child.isolate.is_some() {
            self.isolate = child.isolate;
        }
    }
}

/// A profile exactly as written in `~/.profiles/config.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherits: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Terminal background tint, e.g. "#331420", or "reset".
    #[serde(alias = "color", skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<IdentitySpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aws: Option<AwsSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kube: Option<KubeSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k9s: Option<K9sSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coder: Option<CoderSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terraform: Option<TerraformSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub azure: Option<AzureSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<GithubSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpg: Option<GpgSpec>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub env: IndexMap<String, EnvValue>,
    /// Label -> command printing `KEY=val` lines, all exported at switch time.
    /// The keys only exist at runtime, so they are cleared on the next switch
    /// via `PROFILES_ENVFROM_KEYS` rather than the static reset list.
    #[serde(
        default,
        rename = "envFrom",
        skip_serializing_if = "IndexMap::is_empty"
    )]
    pub env_from: IndexMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
}

/// A profile with its inheritance chain folded in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedProfile {
    pub name: String,
    pub description: Option<String>,
    pub colour: Option<String>,
    pub identity: IdentitySpec,
    pub aws: AwsSpec,
    pub kube: KubeSpec,
    pub k9s: K9sSpec,
    pub coder: CoderSpec,
    pub terraform: TerraformSpec,
    pub azure: AzureSpec,
    pub github: GithubSpec,
    pub gpg: GpgSpec,
    pub env: IndexMap<String, EnvValue>,
    pub env_from: IndexMap<String, String>,
    pub path: Vec<String>,
}

impl ResolvedProfile {
    /// Whether this profile gets its own kubeconfig. Isolation is the default
    /// because the whole point of the system is that a `use-context` in one
    /// terminal cannot leak into another.
    pub fn kube_isolated(&self) -> bool {
        self.kube.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own AWS config and credentials. Isolation is
    /// the default for the same reason as kube: `aws sso login` rewrites the
    /// shared files, and one terminal must not do that to another.
    pub fn aws_isolated(&self) -> bool {
        self.aws.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own k9s config directory.
    pub fn k9s_isolated(&self) -> bool {
        self.k9s.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own coder config directory and login.
    pub fn coder_isolated(&self) -> bool {
        self.coder.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own Terraform CLI config file.
    pub fn terraform_isolated(&self) -> bool {
        self.terraform.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own Azure CLI config.
    pub fn azure_isolated(&self) -> bool {
        self.azure.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own GitHub CLI config.
    pub fn github_isolated(&self) -> bool {
        self.github.isolate.unwrap_or(true)
    }

    /// Whether this profile gets its own GnuPG home, keyring and agent.
    pub fn gpg_isolated(&self) -> bool {
        self.gpg.isolate.unwrap_or(true)
    }

    /// Every environment variable this profile sets, derived plus explicit.
    ///
    /// This is the function the reset list is built from, so anything that
    /// [`crate::profile`] emits must be reported here or it will leak.
    pub fn env_keys(&self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        for k in ALWAYS_OWNED {
            keys.insert((*k).to_string());
        }
        if self.identity.name.is_some() {
            keys.insert("GIT_AUTHOR_NAME".into());
            keys.insert("GIT_COMMITTER_NAME".into());
        }
        if self.identity.email.is_some() {
            keys.insert("GIT_AUTHOR_EMAIL".into());
            keys.insert("GIT_COMMITTER_EMAIL".into());
        }
        // Slot 0 is the per-profile include, always owned; the signing key is 1.
        if self.identity.signing_key.is_some() {
            keys.insert("GIT_CONFIG_KEY_1".into());
            keys.insert("GIT_CONFIG_VALUE_1".into());
        }
        keys.extend(self.env.keys().cloned());
        keys
    }

    /// Secret keys this profile refers to, so `profiles doctor` can flag a reference
    /// to a secret the provider never supplies.
    pub fn secret_refs(&self) -> BTreeSet<String> {
        let mut refs = BTreeSet::new();
        if let Some(v) = self
            .identity
            .signing_key
            .as_ref()
            .and_then(EnvValue::secret_ref)
        {
            refs.insert(v.to_string());
        }
        for v in self.env.values() {
            if let Some(s) = v.secret_ref() {
                refs.insert(s.to_string());
            }
        }
        refs
    }
}

/// Fold a profile's inheritance chain into a [`ResolvedProfile`].
///
/// `base_identity` is the top-level `identity:` from the machine config: it
/// fills any field the root profile leaves unset, so a second user only has to
/// answer the wizard rather than edit every profile.
pub fn resolve(
    name: &str,
    profiles: &IndexMap<String, ProfileSpec>,
    base_identity: Option<&IdentitySpec>,
) -> Result<ResolvedProfile, ConfigError> {
    // Walk up to the root, detecting cycles and missing parents.
    let mut chain: Vec<&str> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut cursor = name;
    loop {
        if !seen.insert(cursor) {
            let mut cycle: Vec<String> = chain.iter().rev().map(|s| (*s).to_string()).collect();
            cycle.push(cursor.to_string());
            return Err(ConfigError::ProfileCycle {
                profile: name.to_string(),
                chain: cycle.join(" -> "),
            });
        }
        let spec = profiles.get(cursor).ok_or_else(|| {
            if cursor == name {
                ConfigError::UnknownProfile {
                    name: name.to_string(),
                    known: profiles.keys().cloned().collect(),
                }
            } else {
                ConfigError::UnknownParent {
                    profile: name.to_string(),
                    parent: cursor.to_string(),
                }
            }
        })?;
        chain.push(cursor);
        match spec.inherits.as_deref() {
            Some(parent) => cursor = parent,
            None => break,
        }
    }

    let mut out = ResolvedProfile {
        name: name.to_string(),
        description: None,
        colour: None,
        identity: base_identity.cloned().unwrap_or_default(),
        aws: AwsSpec::default(),
        kube: KubeSpec::default(),
        k9s: K9sSpec::default(),
        coder: CoderSpec::default(),
        terraform: TerraformSpec::default(),
        azure: AzureSpec::default(),
        github: GithubSpec::default(),
        gpg: GpgSpec::default(),
        env: IndexMap::new(),
        env_from: IndexMap::new(),
        path: Vec::new(),
    };

    // Root first, leaf last, so the child always wins.
    for step in chain.iter().rev() {
        let spec = &profiles[*step];
        if spec.description.is_some() {
            out.description = spec.description.clone();
        }
        if spec.colour.is_some() {
            out.colour = spec.colour.clone();
        }
        if let Some(id) = &spec.identity {
            out.identity.merge(id);
        }
        if let Some(aws) = &spec.aws {
            out.aws.merge(aws);
        }
        if let Some(kube) = &spec.kube {
            out.kube.merge(kube);
        }
        if let Some(k9s) = &spec.k9s {
            out.k9s.merge(k9s);
        }
        if let Some(coder) = &spec.coder {
            out.coder.merge(coder);
        }
        if let Some(terraform) = &spec.terraform {
            out.terraform.merge(terraform);
        }
        if let Some(azure) = &spec.azure {
            out.azure.merge(azure);
        }
        if let Some(github) = &spec.github {
            out.github.merge(github);
        }
        if let Some(gpg) = &spec.gpg {
            out.gpg.merge(gpg);
        }
        for (k, v) in &spec.env {
            out.env.insert(k.clone(), v.clone());
        }
        for (label, command) in &spec.env_from {
            // `$(...)` reads naturally here too, since the value is always a
            // command; strip it rather than emit a nested substitution.
            let command = eval_body(command).unwrap_or(command);
            out.env_from.insert(label.clone(), command.to_string());
        }
        for p in &spec.path {
            if !out.path.contains(p) {
                out.path.push(p.clone());
            }
        }
    }

    // The description of an inherited profile should not be the parent's.
    if profiles[name].description.is_none() {
        out.description = profiles[name].description.clone();
    }

    Ok(out)
}

/// The union of every profile's variables: the unset list emitted before any
/// profile's exports. Unioning across *all* profiles (not just the one being
/// switched to) is what stops the previous profile leaking into the next.
pub fn all_env_keys(
    profiles: &IndexMap<String, ProfileSpec>,
    base_identity: Option<&IdentitySpec>,
) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = ALWAYS_OWNED.iter().map(|s| (*s).to_string()).collect();
    for name in profiles.keys() {
        // A broken profile must not silently shrink the reset list, but it is
        // reported by `profiles doctor` rather than blocking a shell switch, so fall
        // back to the raw keys we can see without resolving.
        match resolve(name, profiles, base_identity) {
            Ok(p) => keys.extend(p.env_keys()),
            Err(_) => keys.extend(profiles[name].env.keys().cloned()),
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(yaml: &str) -> IndexMap<String, ProfileSpec> {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    fn fixture() -> IndexMap<String, ProfileSpec> {
        spec(
            r##"
normal:
  colour: "#2a2040"
  identity: { name: Jane, email: jane@example.com, signing_key: { secret: git_signing_key } }
  aws: { isolate: true }
  kube: { isolate: true }
  env: { EDITOR: "code --wait" }
  path: ["~/.tenv/bin"]
acme:
  inherits: normal
  colour: "#331420"
  identity: { name: Jane Doe, email: jane@acme.example }
  aws: { isolate: false }
  kube: { context: acme }
  env:
    JIRA_API_TOKEN: { secret: jira_token }
    JIRA_EMAIL: jane@acme.example
  path: ["~/.acme/bin"]
"##,
        )
    }

    #[test]
    fn child_overrides_parent_and_inherits_the_rest() {
        let p = resolve("acme", &fixture(), None).unwrap();
        assert_eq!(p.identity.email.as_deref(), Some("jane@acme.example"));
        // the child turns AWS isolation off; the signing key comes from normal
        assert!(!p.aws_isolated());
        assert_eq!(
            p.identity.signing_key,
            Some(EnvValue::Secret {
                secret: "git_signing_key".into()
            })
        );
        // env unions, child wins; path concatenates parent-then-child
        assert_eq!(p.env.len(), 3);
        assert_eq!(p.path, vec!["~/.tenv/bin", "~/.acme/bin"]);
        assert_eq!(p.colour.as_deref(), Some("#331420"));
    }

    #[test]
    fn base_identity_fills_gaps_in_the_root_profile() {
        let profiles = spec("normal:\n  aws: { isolate: true }\n");
        let base = IdentitySpec {
            name: Some("Jane".into()),
            email: Some("jane@example.com".into()),
            signing_key: None,
        };
        let p = resolve("normal", &profiles, Some(&base)).unwrap();
        assert_eq!(p.identity.name.as_deref(), Some("Jane"));
    }

    #[test]
    fn a_cycle_is_an_error_naming_the_chain() {
        let profiles = spec("a:\n  inherits: b\nb:\n  inherits: a\n");
        let err = resolve("a", &profiles, None).unwrap_err();
        assert!(matches!(err, ConfigError::ProfileCycle { .. }), "{err:?}");
    }

    #[test]
    fn a_missing_parent_names_the_parent_not_the_child() {
        let profiles = spec("a:\n  inherits: ghost\n");
        let err = resolve("a", &profiles, None).unwrap_err();
        match err {
            ConfigError::UnknownParent { parent, .. } => assert_eq!(parent, "ghost"),
            other => panic!("expected UnknownParent, got {other:?}"),
        }
    }

    #[test]
    fn an_unknown_profile_lists_the_known_ones() {
        let err = resolve("nope", &fixture(), None).unwrap_err();
        match err {
            ConfigError::UnknownProfile { known, .. } => {
                assert_eq!(known, vec!["normal", "acme"]);
            }
            other => panic!("expected UnknownProfile, got {other:?}"),
        }
    }

    #[test]
    fn env_keys_include_the_derived_git_and_aws_variables() {
        let p = resolve("acme", &fixture(), None).unwrap();
        let keys = p.env_keys();
        for expected in [
            "GIT_AUTHOR_NAME",
            "GIT_COMMITTER_EMAIL",
            "GIT_CONFIG_VALUE_0",
            "AWS_CONFIG_FILE",
            "AWS_SHARED_CREDENTIALS_FILE",
            "GIT_CONFIG_VALUE_1",
            "JIRA_API_TOKEN",
            "PROFILES_PROFILE",
            "KUBECONFIG",
            "K9S_CONFIG_DIR",
            "CODER_CONFIG_DIR",
            "CODER_SESSION_TOKEN",
        ] {
            assert!(keys.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn k9s_isolation_defaults_to_on_and_a_child_can_turn_it_off() {
        let profiles = spec("base: {}\nchild:\n  inherits: base\n  k9s: { isolate: false }\n");
        assert!(resolve("base", &profiles, None).unwrap().k9s_isolated());
        assert!(!resolve("child", &profiles, None).unwrap().k9s_isolated());
    }

    #[test]
    fn gpg_isolation_defaults_to_on_and_a_child_can_turn_it_off() {
        let profiles = spec("base: {}\nchild:\n  inherits: base\n  gpg: { isolate: false }\n");
        assert!(resolve("base", &profiles, None).unwrap().gpg_isolated());
        assert!(!resolve("child", &profiles, None).unwrap().gpg_isolated());
        // Whichever way it is set, GNUPGHOME is cleared on every switch.
        assert!(all_env_keys(&profiles, None).contains("GNUPGHOME"));
    }

    #[test]
    fn coder_isolation_defaults_to_on_and_the_url_is_inherited() {
        let profiles = spec(
            "base:\n  coder: { url: https://coder.example }\n\
             child:\n  inherits: base\n  coder: { isolate: false }\n",
        );
        assert!(resolve("base", &profiles, None).unwrap().coder_isolated());
        let child = resolve("child", &profiles, None).unwrap();
        assert!(!child.coder_isolated());
        assert_eq!(child.coder.url.as_deref(), Some("https://coder.example"));
    }

    /// `coder:` is optional at every level: a profile without it, with it empty or
    /// with it bare parses and gets the defaults, and saving a profile back never
    /// writes a `coder:` the user did not.
    #[test]
    fn the_coder_block_is_optional() {
        let profiles = spec("none: {}\nempty:\n  coder: {}\nbare:\n  coder:\n");
        for name in ["none", "empty", "bare"] {
            let p = resolve(name, &profiles, None).unwrap();
            assert!(p.coder_isolated(), "{name}");
            assert!(p.coder.url.is_none(), "{name}");
        }
        let saved = serde_yaml_ng::to_string(&spec("none: {}\n")).unwrap();
        assert!(!saved.contains("coder"), "{saved}");
    }

    /// The regression test for the original bug: switching to a profile that
    /// does not set JIRA_API_TOKEN must still unset it.
    #[test]
    fn the_reset_list_is_the_union_over_every_profile() {
        let profiles = fixture();
        let all = all_env_keys(&profiles, None);
        let normal = resolve("normal", &profiles, None).unwrap();
        assert!(!normal.env_keys().contains("JIRA_API_TOKEN"));
        assert!(all.contains("JIRA_API_TOKEN"));
        assert!(all.contains("JIRA_EMAIL"));
    }

    /// Adding a variable to any one profile must widen the reset list with no
    /// other edit. This is the property that keeps the leak fixed.
    #[test]
    fn a_new_variable_joins_the_reset_list_automatically() {
        let mut profiles = fixture();
        let before = all_env_keys(&profiles, None);
        assert!(!before.contains("NEW_TOKEN"));
        profiles
            .get_mut("acme")
            .unwrap()
            .env
            .insert("NEW_TOKEN".into(), EnvValue::Literal("x".into()));
        assert!(all_env_keys(&profiles, None).contains("NEW_TOKEN"));
    }

    #[test]
    fn secret_refs_cover_env_and_the_signing_key() {
        let p = resolve("acme", &fixture(), None).unwrap();
        let refs = p.secret_refs();
        assert!(refs.contains("git_signing_key"));
        assert!(refs.contains("jira_token"));
        assert_eq!(refs.len(), 2);
    }

    #[test]
    fn kube_isolation_defaults_to_on() {
        let profiles = spec("solo: {}\n");
        assert!(resolve("solo", &profiles, None).unwrap().kube_isolated());
    }

    #[test]
    fn eval_body_accepts_only_a_whole_value_substitution() {
        assert_eq!(eval_body("$(gh auth token)"), Some("gh auth token"));
        assert_eq!(eval_body("$( spaced )"), Some("spaced"));
        assert_eq!(eval_body("plain"), None);
        assert_eq!(eval_body("prefix-$(cmd)"), None);
        assert_eq!(eval_body("$()"), None);
        assert_eq!(eval_body(""), None);
    }

    #[test]
    fn env_from_inherits_and_the_child_wins_per_label() {
        let profiles = spec(
            "base:\n  envFrom:\n    tokens: $(base-tool)\n    extra: other-tool\n\
             child:\n  inherits: base\n  envFrom:\n    tokens: child-tool\n",
        );
        let p = resolve("child", &profiles, None).unwrap();
        // The `$(...)` wrapper is sugar and is stripped either way.
        assert_eq!(p.env_from["tokens"], "child-tool");
        assert_eq!(p.env_from["extra"], "other-tool");
        let base = resolve("base", &profiles, None).unwrap();
        assert_eq!(base.env_from["tokens"], "base-tool");
    }

    /// envFrom keys only exist at runtime, so they cannot widen the static
    /// reset list; the dynamic `PROFILES_ENVFROM_KEYS` is what clears them.
    #[test]
    fn env_from_does_not_touch_the_static_reset_list() {
        let profiles = spec("solo:\n  envFrom:\n    probe: some-tool\n");
        let all = all_env_keys(&profiles, None);
        assert!(!all.contains("probe"));
        assert!(all.contains("PROFILES_ENVFROM_KEYS"));
    }

    #[test]
    fn colour_accepts_the_american_spelling_too() {
        let profiles = spec("solo:\n  color: \"#112233\"\n");
        let p = resolve("solo", &profiles, None).unwrap();
        assert_eq!(p.colour.as_deref(), Some("#112233"));
    }
}
