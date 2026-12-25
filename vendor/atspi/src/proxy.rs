//! Connections to the accessibility bus.

pub mod bus {
	#[zbus::proxy(
		interface = "org.a11y.Status",
		default_service = "org.a11y.Bus",
		default_path = "/org/a11y/bus"
	)]
	pub trait Status {
		/// `IsEnabled` property
		#[zbus(property)]
		fn is_enabled(&self) -> zbus::Result<bool>;
		#[zbus(property)]
		fn set_is_enabled(&self, value: bool) -> zbus::Result<()>;

		/// `ScreenReaderEnabled` property
		#[zbus(property)]
		fn screen_reader_enabled(&self) -> zbus::Result<bool>;
		#[zbus(property)]
		fn set_screen_reader_enabled(&self, value: bool) -> zbus::Result<()>;
	}

	#[zbus::proxy(
		interface = "org.a11y.Bus",
		default_service = "org.a11y.Bus",
		default_path = "/org/a11y/bus"
	)]
	pub trait Bus {
		/// `GetAddress` method
		fn get_address(&self) -> zbus::Result<String>;
	}
}

pub mod socket {
	use crate::ObjectRefOwned;

	#[zbus::proxy(
		interface = "org.a11y.atspi.Socket",
		default_path = "/org/a11y/atspi/accessible/root",
		default_service = "org.a11y.atspi.Registry"
	)]
	pub trait Socket {
		/// @plug: a string for the unique bus name of the application, and an object path
		/// for the application's' root object.
		///
		/// This is the entry point for an application that wants to register itself against
		/// the accessibility registry.  The application's root object, which it passes in
		/// @plug, must support the org.a11y.atspi.Application interface.
		///
		/// When an application calls this method on the registry, the following handshake happens:
		///
		/// * Application calls this method on the registry to identify itself.
		/// * The registry sets the "Id" property on the org.a11y.atspi.Application interface on the @plug object.
		/// * The Embed method returns with the bus name and object path for the registry's root object.
		/// Returns: the bus name and object path of the registry's root object.
		fn embed(&self, plug: &(&str, zbus::ObjectPath<'_>)) -> zbus::Result<ObjectRefOwned>;

		/// This method is called by a socket to inform the plug that it is being
		/// embedded. The plug should register the embedding socket as its parent.
		fn embedded(&self, path: zbus::ObjectPath<'_>) -> zbus::Result<()>;

		/// Unembed method
		/// @plug: a string for the unique bus name of the application, and an object path
		/// for the application's' root object.
		///
		/// Unregisters an application from the accesibility registry.  It is not necessary to
		/// call this method; the accessibility registry detects when an application
		/// disconnects from the bus.
		fn unembed(&self, plug: &(&str, zbus::ObjectPath<'_>)) -> zbus::Result<()>;
	}
}
