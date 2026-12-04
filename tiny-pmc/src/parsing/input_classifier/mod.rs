use probabilistic_models::typed_index_collections::{To1, index};
use std::fmt::{Display, Formatter};
use std::path::Path;

#[derive(Default)]
pub struct ModelsAndProps {
    pub prism_files: Vec<InputArg>,
    pub umb_files: Vec<InputArg>,
    pub properties: Vec<InputArg>,
    pub property_names: Vec<InputArg>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputArg {
    File(String),
    Text(String),
}

impl InputArg {
    pub fn as_file(&self) -> Option<&str> {
        match self {
            InputArg::File(file) => Some(file),
            InputArg::Text(_) => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            InputArg::Text(text) => Some(text),
            InputArg::File(_) => None,
        }
    }
}

pub struct Classifier<Out> {
    slots: To1<SlotIndex<usize>, (String, Field<Out>)>,
    rules: Vec<(SlotIndex<usize>, ClassificationRule)>,
}

impl<Out: 'static> Classifier<Out> {
    pub fn empty() -> Self {
        Self {
            slots: To1::default(),
            rules: Vec::new(),
        }
    }

    pub fn with_models_and_props(
        base: impl Fn(&mut Out) -> &mut ModelsAndProps + Copy + 'static,
    ) -> Self {
        let mut c = Self::empty();
        let prism = c.create_slot("PRISM models", move |o| &mut base(o).prism_files);
        let umb = c.create_slot("Universal Markov Binaries", move |o| &mut base(o).umb_files);
        let properties = c.create_slot("properties", move |o| &mut base(o).properties);
        let names = c.create_slot("property names", move |o| &mut base(o).property_names);
        c.register_extension(umb, "umb");
        // `.nm`, `.pm` and `.sm` are deprecated extensions for MDPs, DTMCs and CTMCs
        c.register_extensions(prism, &["prism", "nm", "pm", "sm"]);
        // `.pctl` (DTMC, MDP and PTA properties) and `.csl` (DTMCs) are legacy extensions, `.prctl`
        // is found in some benchmarks
        c.register_extensions(properties, &["props", "pctl", "csl", "prctl"]);
        c.register_text_matcher(
            properties,
            "strings that contain spaces or any of `[`, `]`, `<`, `>`, `=`",
            |a| a.contains(['[', ']', ' ', '<', '>', '=']),
        );
        c.register_text_matcher(names, "strings that contain neither `/` nor `\\`", |a| {
            !a.contains(['/', '\\'])
        });
        c
    }

    pub fn create_slot(
        &mut self,
        name: &str,
        field: impl Fn(&mut Out) -> &mut Vec<InputArg> + 'static,
    ) -> SlotIndex<usize> {
        self.slots.add((name.to_string(), Box::new(field)))
    }

    pub fn register_extension(&mut self, slot: SlotIndex<usize>, extension: &str) {
        let ext = format!(".{}", extension.to_lowercase());
        self.rules.push((slot, ClassificationRule::Extension(ext)));
    }

    pub fn register_extensions(&mut self, slot: SlotIndex<usize>, extensions: &[&str]) {
        for extension in extensions {
            self.register_extension(slot, extension);
        }
    }

    pub fn register_text_matcher(
        &mut self,
        slot: SlotIndex<usize>,
        description: &str,
        matcher: impl Fn(&str) -> bool + 'static,
    ) {
        let rule = ClassificationRule::Text {
            description: description.to_string(),
            matcher: Box::new(matcher),
        };
        self.rules.push((slot, rule));
    }

    pub fn classify_inputs(&self, args: &[String]) -> Result<Out, ClassificationError>
    where
        Out: Default,
    {
        let args = self.expand_dirs_and_dot_all(args)?;
        // Split out extension rules, as we want to handle those first.
        let (extension_rules, text_rules): (Vec<_>, Vec<_>) = self
            .rules
            .iter()
            .partition(|(_, rule)| matches!(rule, ClassificationRule::Extension(_)));
        let mut out = Out::default();
        for arg in &args {
            let (slot, input) = extension_rules
                .iter()
                .chain(&text_rules)
                .find_map(|(slot, m)| Some((slot, m.matches(arg)?)))
                .ok_or_else(|| UnrecognisedInput {
                    input: arg.clone(),
                    supported: self.description(),
                })?;
            (self.slots[*slot].1)(&mut out).push(input);
        }
        Ok(out)
    }

    fn expand_dirs_and_dot_all(&self, args: &[String]) -> Result<Vec<String>, ClassificationError> {
        let mut out = Vec::new();
        for a in args {
            let p = Path::new(a);
            let (dir, stem) = if p.is_dir() {
                (p, None)
            } else if a.to_lowercase().ends_with(".all") {
                let stem = Path::new(&a[..a.len() - 4]);
                let dir = stem
                    .parent()
                    .filter(|d| !d.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                (dir, stem.file_name())
            } else {
                out.push(a.clone());
                continue;
            };
            let mut hits: Vec<_> = std::fs::read_dir(dir)
                .map_err(|error| ClassificationError::Io {
                    path: dir.display().to_string(),
                    error,
                })?
                .filter_map(|e| Some(e.ok()?.path()))
                .filter(|f| {
                    f.is_file() && f.to_str().is_some_and(|f| self.is_file_name_accepted(f))
                })
                .filter(|f| stem.is_none_or(|s| f.file_stem() == Some(s)))
                .collect();
            hits.sort();
            if hits.is_empty() && stem.is_some() {
                out.push(a.clone());
            } else {
                out.extend(hits.iter().map(|f| f.display().to_string()));
            }
        }
        Ok(out)
    }

    fn is_file_name_accepted(&self, path: &str) -> bool {
        self.rules.iter().any(|(_, m)| {
            matches!(m, ClassificationRule::Extension(_)) && m.matches(path).is_some()
        })
    }

    pub fn description(&self) -> String {
        let mut descriptions = Vec::new();
        for (slot, (name, _)) in self.slots.enumerate() {
            let mut accepted = Vec::new();
            for (rule_slot, rule) in &self.rules {
                if *rule_slot != slot {
                    continue;
                }
                match rule {
                    ClassificationRule::Extension(ext) => accepted.push(format!("`{ext}`")),
                    ClassificationRule::Text { description, .. } => {
                        accepted.push(description.clone())
                    }
                }
            }
            if !accepted.is_empty() {
                descriptions.push(format!("- {name}: {}", accepted.join(", ")));
            }
        }
        descriptions.join("\n")
    }
}

#[derive(Debug)]
pub enum ClassificationError {
    UnrecognisedInput(UnrecognisedInput),
    Io { path: String, error: std::io::Error },
}

impl From<UnrecognisedInput> for ClassificationError {
    fn from(value: UnrecognisedInput) -> Self {
        Self::UnrecognisedInput(value)
    }
}

impl Display for ClassificationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ClassificationError::UnrecognisedInput(err) => write!(f, "{err}"),
            ClassificationError::Io { path, error } => {
                write!(f, "Could not read directory `{path}`: {error}")
            }
        }
    }
}

#[derive(Debug)]
pub struct UnrecognisedInput {
    pub input: String,
    pub supported: String,
}

impl Display for UnrecognisedInput {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Input `{}` was not recognised. Supported inputs:\n{}",
            self.input, self.supported
        )
    }
}

index!(SlotIndex);

type Field<Out> = Box<dyn Fn(&mut Out) -> &mut Vec<InputArg>>;

enum ClassificationRule {
    Extension(String),
    Text {
        description: String,
        matcher: Box<dyn Fn(&str) -> bool>,
    },
}

impl ClassificationRule {
    fn matches(&self, arg: &str) -> Option<InputArg> {
        match self {
            ClassificationRule::Extension(ext) if arg.to_lowercase().ends_with(ext) => {
                Some(InputArg::File(arg.to_string()))
            }
            ClassificationRule::Text { matcher, .. } if matcher(arg) => {
                Some(InputArg::Text(arg.to_string()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ClassificationError, Classifier, InputArg, ModelsAndProps, UnrecognisedInput};

    const VALID_PROPERTIES: &[&str] = &[
        r#"P=? [ F "goal" ]"#,
        r#"P=?[F"goal"]"#,
        r#"Pmin=? [ "safe" U "goal" ]"#,
        r#"P>=0.5 [ !"bad" U<=5 "goal" ]"#,
        r#"P=? [ F[2,5] "goal" ]"#,
        r#"R{"energy"}max=? [ C<=100 ]"#,
        r#"LRA=? [ "up" ]"#,
        r#"E [ F "goal" ]"#,
        r#""goal" | "fail""#,
        r#"x>3"#,
        r#"filter(forall, P>=1 [ F "done" ], "init")"#,
        r#""reach": Pmax=? [ F "goal" ]"#,
        // Contain substrings that look like file extensions or file paths
        r#"P=? [ F "model.prism" ]"#,
        r#"Rmax=? [ F "goal.props" ]"#,
        r#"P=? [ F "a/b.nm" ]"#,
    ];

    // Each should be classified as a property string, so the property parser can report the error.
    const INVALID_PROPERTIES: &[&str] = &[
        r#"P=? [ F "goal""#,
        r#"P=? F "goal" ]"#,
        r#"P=? [ F "goal" ]]"#,
        r#"Pmax=? [ F goal" ]"#,
        r#"P=?"#,
        r#"[ F "goal" ]"#,
        r#"Pmax=? [ "safe" U ]"#,
        r#"P=? ( F "goal" )"#,
        r#"R{"energy}max=? [ C<=100 ]"#,
        r#"P=? [ F "model.prism""#,
    ];

    const PRISM_FILES: &[&str] = &[
        "model.prism",
        "brp.pm",
        "consensus.nm",
        "embedded.sm",
        "../models/coin2.nm",
        r"C:\models\die.pm",
        "my model.prism",
        "crowds[N=5].pm",
        "model.props.prism",
        "MODEL.PRISM",
        "Brp.Pm",
        "consensus.NM",
        "embedded.Sm",
    ];

    const UMB_FILES: &[&str] = &[
        "model.umb",
        "out/brp.umb",
        "zeroconf-N=1000.umb",
        "model.prism.umb",
        "MODEL.UMB",
        "out/brp.Umb",
    ];

    const PROPERTY_FILES: &[&str] = &[
        "props.props",
        "coin[K=2].props",
        "my properties.props",
        "model.prism.props",
        "PROPS.PROPS",
        "coin.Props",
        "brp.pctl",
        "embedded.csl",
        "wlan.prctl",
        "BRP.PCTL",
        "embedded.Csl",
        "wlan.PrCtl",
    ];

    const PROPERTY_NAMES: &[&str] = &[
        "reach_goal",
        "safety-check",
        "Pmax",
        "goal.reach",
        "prism",
        "props",
    ];

    const UNKNOWN_EXTENSION_FILES: &[&str] = &[
        "models/model.txt",
        "../models/coin2",
        r"C:\models\die.pm.bak",
        "out/model.umb.gz",
    ];

    #[derive(Debug, Default, PartialEq)]
    struct Classification<'a> {
        prism_files: Vec<&'a str>,
        umb_files: Vec<&'a str>,
        property_files: Vec<&'a str>,
        property_strings: Vec<&'a str>,
        property_names: Vec<&'a str>,
    }

    #[derive(Debug, PartialEq)]
    enum Source<'a> {
        File(&'a str),
        String(&'a str),
    }

    fn try_parse(arguments: &[&str]) -> Result<ModelsAndProps, ClassificationError> {
        let arguments: Vec<String> = arguments.iter().map(|a| a.to_string()).collect();
        Classifier::with_models_and_props(|o| o).classify_inputs(&arguments)
    }

    fn parse(arguments: &[&str]) -> ModelsAndProps {
        try_parse(arguments).unwrap()
    }

    fn parse_err(arguments: &[&str]) -> UnrecognisedInput {
        match try_parse(arguments) {
            Err(ClassificationError::UnrecognisedInput(err)) => err,
            _ => panic!("expected an unrecognised input for arguments {arguments:?}"),
        }
    }

    fn files(args: &[InputArg]) -> Vec<&str> {
        args.iter().map(|a| a.as_file().unwrap()).collect()
    }

    fn texts(args: &[InputArg]) -> Vec<&str> {
        args.iter().map(|a| a.as_text().unwrap()).collect()
    }

    fn classify(inputs: &ModelsAndProps) -> Classification<'_> {
        let mut classification = Classification {
            prism_files: files(&inputs.prism_files),
            umb_files: files(&inputs.umb_files),
            property_names: texts(&inputs.property_names),
            ..Default::default()
        };
        for source in &inputs.properties {
            match source {
                InputArg::File(file) => classification.property_files.push(file),
                InputArg::Text(string) => classification.property_strings.push(string),
            }
        }
        classification
    }

    fn sources(inputs: &ModelsAndProps) -> Vec<Source<'_>> {
        inputs
            .properties
            .iter()
            .map(|source| match source {
                InputArg::File(file) => Source::File(file),
                InputArg::Text(string) => Source::String(string),
            })
            .collect()
    }

    fn assert_single_inputs(
        inputs: &[&'static str],
        expected: impl Fn(&'static str) -> Classification<'static>,
    ) {
        for &input in inputs {
            let args = parse(&[input]);
            assert_eq!(classify(&args), expected(input), "input: {input:?}");
        }
    }

    #[test]
    fn empty_input() {
        let args = parse(&[]);
        assert_eq!(classify(&args), Classification::default());
    }

    #[test]
    fn single_valid_property() {
        assert_single_inputs(VALID_PROPERTIES, |input| Classification {
            property_strings: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_invalid_property() {
        assert_single_inputs(INVALID_PROPERTIES, |input| Classification {
            property_strings: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_prism_file() {
        assert_single_inputs(PRISM_FILES, |input| Classification {
            prism_files: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_umb_file() {
        assert_single_inputs(UMB_FILES, |input| Classification {
            umb_files: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_property_file() {
        assert_single_inputs(PROPERTY_FILES, |input| Classification {
            property_files: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_property_name() {
        assert_single_inputs(PROPERTY_NAMES, |input| Classification {
            property_names: vec![input],
            ..Default::default()
        });
    }

    #[test]
    fn single_unknown_extension_file() {
        for &input in UNKNOWN_EXTENSION_FILES {
            assert_eq!(parse_err(&[input]).input, input, "input: {input:?}");
        }
    }

    #[test]
    fn unknown_extension_file_among_valid_arguments() {
        let err = parse_err(&["brp.pm", "brp.props", "models/brp.txt", "reach_goal"]);
        assert_eq!(err.input, "models/brp.txt");
    }

    #[test]
    fn prism_file_with_property_file_and_names() {
        let args = parse(&["brp.pm", "brp.props", "reach_goal", "phi"]);
        assert_eq!(
            classify(&args),
            Classification {
                prism_files: vec!["brp.pm"],
                property_files: vec!["brp.props"],
                property_names: vec!["reach_goal", "phi"],
                ..Default::default()
            }
        );
    }

    #[test]
    fn umb_file_with_inline_properties() {
        let args = parse(&[
            r#"P=? [ F "out.umb" ]"#,
            "model.umb",
            r#"Rmin=? [ F "goal" ]"#,
        ]);
        assert_eq!(
            classify(&args),
            Classification {
                umb_files: vec!["model.umb"],
                property_strings: vec![r#"P=? [ F "out.umb" ]"#, r#"Rmin=? [ F "goal" ]"#],
                ..Default::default()
            }
        );
    }

    #[test]
    fn property_sources_keep_order() {
        let args = parse(&[
            "a.props",
            r#"P=? [ F "goal" ]"#,
            "b.props",
            r#"P=? [ F "goal""#,
        ]);
        assert_eq!(
            sources(&args),
            vec![
                Source::File("a.props"),
                Source::String(r#"P=? [ F "goal" ]"#),
                Source::File("b.props"),
                Source::String(r#"P=? [ F "goal""#),
            ]
        );
    }

    #[test]
    fn property_names_keep_order() {
        let args = parse(&[
            "phi",
            "reach_goal",
            "model.prism",
            "Pmax",
            r#"P=? [ F "goal" ]"#,
            "a",
        ]);
        assert_eq!(
            classify(&args).property_names,
            vec!["phi", "reach_goal", "Pmax", "a"]
        );
    }

    #[test]
    fn all_kinds_interleaved() {
        let args = parse(&[
            "prop1",
            "crowds[N=5].pm",
            r#"Pmax=? [ F<=10 "done" ]"#,
            "zeroconf-N=1000.umb",
            "coin[K=2].props",
            "consensus.nm",
            "Pmax",
            r#"P=?[F"out.umb""#,
            "model.umb",
        ]);
        assert_eq!(
            classify(&args),
            Classification {
                prism_files: vec!["crowds[N=5].pm", "consensus.nm"],
                umb_files: vec!["zeroconf-N=1000.umb", "model.umb"],
                property_files: vec!["coin[K=2].props"],
                property_strings: vec![r#"Pmax=? [ F<=10 "done" ]"#, r#"P=?[F"out.umb""#],
                property_names: vec!["prop1", "Pmax"],
            }
        );
    }

    #[test]
    fn duplicate_arguments_are_kept() {
        let args = parse(&["model.prism", "model.prism", "phi", "phi"]);
        assert_eq!(
            classify(&args),
            Classification {
                prism_files: vec!["model.prism", "model.prism"],
                property_names: vec!["phi", "phi"],
                ..Default::default()
            }
        );
    }
}
