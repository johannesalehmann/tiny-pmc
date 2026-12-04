mod constants;
pub use constants::{ConstParsingError, parse_const_assignments};

mod prism;
pub use prism::parse_prism_and_print_errors;

mod inputs;
pub use inputs::{InputError, Inputs};

mod input_classifier;
pub use input_classifier::{
    ClassificationError, Classifier, InputArg, ModelsAndProps, SlotIndex, UnrecognisedInput,
};

mod properties;
pub use properties::{
    FormulaProcessingError, from_unprocessed_to_explicit_properties, parse_properties,
};

// TODO: This module throws together a bunch of fairly disparate functions. Can we organise it in a
//  cleaner way?
