use super::model_and_prop_args::{ModelAndPropArgs, UnknownExtension};
use crate::parsing::PropertySource;
use crate::{ExplicitModel, ExplicitQueries, PrismModel, PrismQueries};
use probabilistic_models::base_model::BaseModelEnum;
use probabilistic_models::traits::ReadAtomicPropositionsMaybe;
use probabilistic_models::typed_index_collections::NamedTo1;
use probabilistic_properties::NamedQueries;
use std::fmt::{Display, Formatter};
use std::path::Path;

pub enum Inputs {
    Prism {
        model: PrismModel,
        queries: PrismQueries,
    },
    Explicit {
        model: ExplicitModel,
        queries: ExplicitQueries,
    },
}

#[derive(Debug)]
pub enum InputError {
    UnknownExtension(UnknownExtension),
    InputFileError { path: String, error: std::io::Error },
    NoModelFile,
    MultipleInputFiles(Vec<String>),
    ModelAndPropertyParsingError,
}
impl From<UnknownExtension> for InputError {
    fn from(value: UnknownExtension) -> Self {
        Self::UnknownExtension(value)
    }
}

trait WithPath<T> {
    fn with_path(self, path: &str) -> Result<T, InputError>;
}

impl<T> WithPath<T> for Result<T, std::io::Error> {
    fn with_path(self, path: &str) -> Result<T, InputError> {
        self.map_err(|error| InputError::InputFileError {
            path: path.to_string(),
            error,
        })
    }
}

impl Display for InputError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            InputError::InputFileError { path, error } => {
                write!(f, "Could not read file `{path}`: {error}")
            }
            InputError::NoModelFile => {
                write!(
                    f,
                    "No model file provided (recognised extensions: `.prism`, `.umb`, `.nm`, `.pm`, `.sm`)"
                )
            }
            InputError::MultipleInputFiles(files) => {
                write!(
                    f,
                    "More than one model file provided ({})",
                    files
                        .into_iter()
                        .map(|f| format!("`{}`", f))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            InputError::ModelAndPropertyParsingError => {
                // This error is already printed when it is produced
                Ok(())
            }
            InputError::UnknownExtension(ex) => {
                write!(f, "{ex}")
            }
        }
    }
}

impl Inputs {
    pub fn from_cli_args(args: &[String]) -> Result<Inputs, InputError> {
        let args = ModelAndPropArgs::from_cli_args(&expand_dirs_and_dot_all(args)?)?;
        Self::new(args)
    }

    pub fn new(args: ModelAndPropArgs) -> Result<Inputs, InputError> {
        if args.prism_files.is_empty() && args.umb_files.is_empty() {
            return Err(InputError::NoModelFile);
        }
        if args.prism_files.len() + args.umb_files.len() > 1 {
            let files = args
                .prism_files
                .into_iter()
                .chain(args.umb_files.into_iter())
                .collect::<Vec<_>>();
            return Err(InputError::MultipleInputFiles(files));
        }

        let property_strings: Vec<_> = args
            .property_sources
            .into_iter()
            .map(|p| match p {
                PropertySource::File(path) => read_input_file(&path),
                PropertySource::String(val) => Ok(val),
            })
            .collect::<Result<_, _>>()?;

        if let Some(prism_file) = args.prism_files.get(0) {
            let source = read_input_file(prism_file)?;
            let parsed_model_and_objectives = crate::parsing::parse_prism_and_print_errors(
                Some(&prism_file),
                &source,
                &property_strings,
            );
            match parsed_model_and_objectives {
                Some((model, queries)) => Ok(Inputs::Prism {
                    model,
                    queries: Self::filter_queries(queries, args.property_names),
                }),
                None => Err(InputError::ModelAndPropertyParsingError),
            }
        } else {
            // TODO: Proper error handling in this path
            let umb_file = args.umb_files.get(0).unwrap();
            let model = umb_parser::parse_umb(umb_file).unwrap();

            let Some(unprocessed_queries) = crate::parsing::parse_properties(&property_strings)
            else {
                return Err(InputError::ModelAndPropertyParsingError);
            };
            let no_players = NamedTo1::new();
            let players = match &model.base {
                BaseModelEnum::NonstochasticGame(game) => &game.players.players,
                BaseModelEnum::StochasticGame(game) => &game.players.players,
                _ => &no_players,
            };
            let queries = if let Some(ap_model) = model.as_ref().try_with_atomic_propositions() {
                crate::parsing::from_unprocessed_to_explicit_properties(
                    unprocessed_queries,
                    &ap_model,
                    players,
                )
                .unwrap()
            } else {
                if !unprocessed_queries.is_empty() {
                    println!(
                        "Warning: UMB model did not come with atomic propositions. Thus, the queries cannot be parsed."
                    )
                }
                NamedQueries::new()
            };

            Ok(Inputs::Explicit {
                model,
                queries: Self::filter_queries(queries, args.property_names),
            })
        }
    }

    fn filter_queries<I, F, E, C>(
        queries: NamedQueries<I, F, E, C>,
        names: Vec<String>,
    ) -> NamedQueries<I, F, E, C> {
        // TODO: This isn't quite doing what it's supposed to do: If names contains a query that
        //  doesn't exist, it will just ignore that, instead of flagging an error.
        if names.is_empty() {
            queries
        } else {
            queries.filtered_by_name(|n| names.iter().any(|name| name == n))
        }
    }
}

fn expand_dirs_and_dot_all(args: &[String]) -> Result<Vec<String>, InputError> {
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
            .with_path(a)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|f| f.is_file() && f.to_str().is_some_and(is_known_file))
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

fn is_known_file(path: &str) -> bool {
    ModelAndPropArgs::from_cli_args(&[path.to_string()]).is_ok_and(|a| {
        !a.prism_files.is_empty()
            || !a.umb_files.is_empty()
            || matches!(a.property_sources.first(), Some(PropertySource::File(_)))
    })
}

fn read_input_file(path: &str) -> Result<String, InputError> {
    std::fs::read_to_string(path).with_path(path)
}
