//! What an app declares about itself to the mesh, once, at start. Nothing here has a default: the
//! SDK knows no app, no tag and no relay of its own.

/// The app, as the mesh shows and treats it.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// The app's software id: on its card, in its file in the apps folder, in the membership.
    pub software: String,
    /// The app's name for people: the Keychain item of its key is `<app> mesh identity`.
    pub app: String,
    /// The version the app's card says (`Card::version`); with a frame, also its mesh plugin's.
    pub version: String,
    /// How early this app serves models on its computer (`Card::sharing_priority`): the highest
    /// first. An app hands a tag over to an app of a higher priority that serves it.
    pub sharing_priority: u32,
    /// Whether this app gives its own model up to an app of a higher priority on its computer
    /// that serves the same tags ([`crate::handover`]). An app that cannot stop its model while
    /// another serves it says false: it keeps serving and lending its own.
    pub hands_over: bool,
    /// What an empty tag means: a claim or a model card from a peer that predates tags.
    pub default_tag: String,
    /// The relays this app uses when its options name none.
    pub relays: Vec<String>,
    /// What this computer lends its members besides its models (`model@1`, always lent while
    /// `mesh.lend` is on).
    pub lends: Vec<Lent>,
}

/// Methods this app lends to members, and how a member's call to them may name files here.
#[derive(Debug, Clone, Default)]
pub struct Lent {
    /// The methods, exactly.
    pub methods: Vec<String>,
    /// The params of these methods that name a file on this computer (a string or a list of
    /// strings): each must be a file a member sent (`mesh.file.send`) or a key [`Lent::is_key`]
    /// accepts.
    pub file_params: Vec<String>,
    /// Whether a value of a file param is one of the app's own keys (resolved by the app, never a
    /// path). None: every value must be a file a member sent.
    pub is_key: Option<fn(&str) -> bool>,
}
