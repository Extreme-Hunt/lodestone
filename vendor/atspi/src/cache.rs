//! Common types for `org.a11y.atspi.Cache` events.
//!

use crate::{InterfaceSet, ObjectRefOwned, Role, StateSet};
use serde::{Deserialize, Serialize};
use zbus::Type;

/// The item type provided by `Cache:Add` signals
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Debug, Serialize, Deserialize, Type, PartialEq, Eq, Hash)]
pub struct CacheItem {
	/// The accessible object (within the application)   (so)
	pub object: ObjectRefOwned,
	/// The application (root object(?)    (so)
	pub app: ObjectRefOwned,
	/// The parent object.  (so)
	pub parent: ObjectRefOwned,
	/// The accessbile index in parent.  i
	pub index: i32,
	/// Child count of the accessible  i
	pub children: i32,
	/// The exposed interface(s) set.  as
	pub ifaces: InterfaceSet,
	/// The short localized name.  s
	pub short_name: String,
	/// `ObjectRef` role. u
	pub role: Role,
	/// More detailed localized name.
	pub name: String,
	/// The states applicable to the accessible.  au
	pub states: StateSet,
}

impl Default for CacheItem {
	fn default() -> Self {
		Self {
			object: ObjectRefOwned::from_static_str_unchecked(
				":0.0",
				"/org/a11y/atspi/accessible/object",
			),
			app: ObjectRefOwned::from_static_str_unchecked(
				":0.0",
				"/org/a11y/atspi/accessible/application",
			),
			parent: ObjectRefOwned::from_static_str_unchecked(
				":0.0",
				"/org/a11y/atspi/accessible/parent",
			),
			index: 0,
			children: 0,
			ifaces: InterfaceSet::empty(),
			short_name: String::default(),
			role: Role::Invalid,
			name: String::default(),
			states: StateSet::empty(),
		}
	}
}
