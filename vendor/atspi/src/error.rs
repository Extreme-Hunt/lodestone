use std::fmt;

/// What isn't valid on the accessibility bus.
#[derive(Clone, Debug)]
pub enum AtspiError {
	/// Converting one type into another failed.
	Conversion(&'static str),
	/// No path on a message.
	MissingPath,
	/// No name on a message.
	MissingName,
	/// A number that isn't a role.
	UnknownRole(u32),
	/// Text that isn't what it should be.
	ParseError(&'static str),
}

impl std::error::Error for AtspiError {}

impl fmt::Display for AtspiError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Conversion(e) => write!(f, "atspi: conversion failure: {e}"),
			Self::MissingPath => f.write_str("Missing path"),
			Self::MissingName => f.write_str("Missing name"),
			Self::UnknownRole(e) => write!(f, "atspi: Unknown role: {e}"),
			Self::ParseError(e) => f.write_str(e),
		}
	}
}
