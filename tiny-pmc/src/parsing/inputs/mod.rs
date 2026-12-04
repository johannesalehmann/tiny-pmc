use super::input_classifier::{ClassificationError, Classifier, InputArg, ModelsAndProps};
use crate::{ExplicitModel, ExplicitQueries, PrismModel, PrismQueries};
use probabilistic_models::base_model::BaseModelEnum;
use probabilistic_models::traits::ReadAtomicPropositionsMaybe;
use probabilistic_models::typed_index_collections::NamedTo1;
use probabilistic_properties::NamedQueries;
use std::fmt::{Display, Formatter};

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
    ClassificationError(ClassificationError),
    InputFileError { path: String, error: std::io::Error },
    NoModelFile,
    MultipleInputFiles(Vec<String>),
    ModelAndPropertyParsingError,
}
impl From<ClassificationError> for InputError {
    fn from(value: ClassificationError) -> Self {
        Self::ClassificationError(value)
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
            InputError::ClassificationError(err) => {
                write!(f, "{err}")
            }
        }
    }
}

impl Inputs {
    pub fn from_cli_args(args: &[String]) -> Result<Inputs, InputError> {
        let classifier = Classifier::with_models_and_props(|o| o);
        Self::new(&classifier.classify_inputs(args)?)
    }

    pub fn new(args: &ModelsAndProps) -> Result<Inputs, InputError> {
        let prism_files = &args.prism_files;
        let umb_files = &args.umb_files;
        if prism_files.is_empty() && umb_files.is_empty() {
            return Err(InputError::NoModelFile);
        }
        if prism_files.len() + umb_files.len() > 1 {
            let files = prism_files
                .iter()
                .chain(umb_files)
                .map(|f| f.as_file().unwrap().to_string())
                .collect();
            return Err(InputError::MultipleInputFiles(files));
        }

        let property_strings: Vec<_> = args
            .properties
            .iter()
            .map(|p| match p {
                InputArg::File(path) => read_input_file(path),
                InputArg::Text(val) => Ok(val.clone()),
            })
            .collect::<Result<_, _>>()?;
        let property_names: Vec<_> = args
            .property_names
            .iter()
            .map(|n| n.as_text().unwrap().to_string())
            .collect();

        if let Some(prism_file) = prism_files.first() {
            let prism_file = prism_file.as_file().unwrap();
            let source = read_input_file(prism_file)?;
            let parsed_model_and_objectives = crate::parsing::parse_prism_and_print_errors(
                Some(prism_file),
                &source,
                &property_strings,
            );
            match parsed_model_and_objectives {
                Some((model, queries)) => Ok(Inputs::Prism {
                    model,
                    queries: Self::filter_queries(queries, property_names),
                }),
                None => Err(InputError::ModelAndPropertyParsingError),
            }
        } else {
            // TODO: Proper error handling in this path
            let umb_file = umb_files[0].as_file().unwrap();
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
                queries: Self::filter_queries(queries, property_names),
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

fn read_input_file(path: &str) -> Result<String, InputError> {
    std::fs::read_to_string(path).with_path(path)
}
