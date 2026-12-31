//! `mesh@1`: the network of one person's computers and the apps on them that carry this SDK.
//!
//! A node is one installation with one Ed25519 key; the key is its address. A *cortex* is one
//! person's set of nodes: a signed membership log every member holds. Members connect to each other
//! (direct on a LAN, hole-punched or relayed elsewhere) and exchange capability cards. A project
//! lives on its own computer, and every member's window can work in it there (`mesh.link`). Every
//! member lends its model to every other unless its person turns that off (`mesh.lend`), through
//! the frame's own `model` contract, forwarded; a
//! request names the work it is for (a tag the app declares), and only a model tagged for that work takes
//! it. One invitation joins a computer, Remove takes it out; what runs where
//! is decided from the cards.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The mesh's category and contract.
pub const CATEGORY: &str = "mesh";
pub const CONTRACT: &str = "mesh@1";

pub mod methods {
    /// `{}` -> [`super::MeshStatus`].
    pub const STATUS: &str = "mesh.status";
    /// `{}` -> [`super::PairCode`]: an invitation for one other computer to join with (one hour,
    /// used once).
    pub const PAIR_START: &str = "mesh.pair.start";
    /// [`super::PairJoinParams`] -> [`super::Member`]: join the cortex a code was shown on.
    pub const PAIR_JOIN: &str = "mesh.pair.join";
    /// `{}` -> `{}`: stop showing a code.
    pub const PAIR_CANCEL: &str = "mesh.pair.cancel";
    /// `{}` -> [`super::MembersResult`].
    pub const MEMBERS: &str = "mesh.members";
    /// [`super::NodeParams`] -> `{}`: a member is taken out of the network (its connections close
    /// and it finds itself alone).
    pub const REVOKE: &str = "mesh.revoke";
    /// `{}` -> `{}`: this computer leaves its network: the others drop it, it keeps nothing of
    /// the network and can be invited into another.
    pub const LEAVE: &str = "mesh.leave";
    /// `{}` -> [`super::Card`]: this node's capability card.
    pub const CARD: &str = "mesh.card";
    /// [`super::PeersParams`] -> [`super::PeersResult`]. `{}`: every member, whether it is there, and
    /// the cards held here. With `offers` or `software`: only the members that are there with one of
    /// them, the nearest first, each with its card, read from it when it is not held here.
    pub const PEERS: &str = "mesh.peers";
    /// [`super::CallParams`] -> the called method's result (stream items pass through): one call on
    /// a member's frame (what members lend: its model's methods).
    pub const CALL: &str = "mesh.call";
    /// [`super::NameParams`] -> `{}`: this node's name as the others see it.
    pub const NAME: &str = "mesh.name";
    /// [`super::PlaceEndParams`] -> `{}`: the session's run is over: what its claims hold is given
    /// back, its place in the claims' line goes, and its model calls stay here again.
    pub const PLACE_END: &str = "mesh.place.end";
    /// `{}` -> [`super::ProjectsResult`]: every project of the network, this computer's and every
    /// member's, with its description and computer. A project is worked on at its own computer.
    pub const PROJECTS: &str = "mesh.projects";
    /// [`super::NodeParams`] -> [`super::Link`]: a local address that leads to a member's frame
    /// (each connection to it is carried over the mesh), and the token that frame takes. The
    /// window talks to the computer of the project it shows through it.
    pub const LINK: &str = "mesh.link";
    /// [`super::ClaimParams`] -> [`super::Placement`]: a resource of the network for one use by a
    /// session (`kind: model`: one model call, on a model tagged for the request's `tag`, whatever
    /// its family). The computers that serve the tag are asked for one slot, the nearest first,
    /// and each one decides for its own model: it grants while it has a slot free, as many slots
    /// as it has, to any number of sessions from any computer. When none grants now the claim
    /// waits at every model it could use and the first grant wins. The frame then routes the
    /// session's calls there.
    pub const CLAIM: &str = "mesh.claim";
    /// [`super::ClaimParams`] -> `{}`: the use is over; the resource is free for the next run.
    pub const RELEASE: &str = "mesh.release";
    /// [`super::ReserveParams`] -> `{reserved: [plugin]}`: hold part of this computer's own model
    /// of a tag for one session beyond its calls: its context stays in the model's pool between
    /// them (a session that leads others' work and waits for them with a large conversation).
    /// Another use is given the model only when it fits beside the reservation; the session's own
    /// calls here run inside it. `reserve: false` gives it back. Kept in memory: the session states
    /// it again when it goes on.
    pub const RESERVE: &str = "mesh.reserve";
    /// [`super::LendParams`] -> [`super::MeshStatus`]: whether members may use this computer's
    /// model (off: its card shows no model and its claims are refused); this computer still uses
    /// theirs.
    pub const LEND: &str = "mesh.lend";
    /// [`super::AllowParams`] -> [`super::MeshStatus`]: whether one member may work on this
    /// computer (what the app declares it lets a member do). A member not allowed is
    /// offered nothing here (its card from this computer has no projects) and its window refused.
    pub const ALLOW: &str = "mesh.allow";
    /// `{}` -> [`super::ServicesResult`]: every shared service this computer and its members offer
    /// (`crate::contracts::service`), with what each takes from this computer.
    pub const SERVICES: &str = "mesh.services";
    /// [`super::ServiceCallParams`] -> the method's result (stream items pass through): one call
    /// of a shared service. `edit` and `run` go to this machine's provider (this app, or another
    /// app on this machine); `read` goes to `node`, or the first provider found.
    pub const SERVICE_CALL: &str = "mesh.service.call";

    // --- sharing on the mesh ---

    /// [`super::ShareSetParams`] -> [`super::ShareInfo`]: the person shares one thing (a scope,
    /// `preview:<id>`, `board:<id>`) with one member or with every member, in a role
    /// (`crate::contracts::service::Role`). Recorded with the moment of consent; checked on every
    /// call and every forward that names the scope.
    pub const SHARE_SET: &str = "mesh.share.set";
    /// [`super::ShareRevokeParams`] -> `{}`: the share is taken back (retired).
    pub const SHARE_REVOKE: &str = "mesh.share.revoke";
    /// [`super::ShareListParams`] -> [`super::SharesResult`]: what this computer shares now.
    pub const SHARE_LIST: &str = "mesh.share.list";
    /// [`super::MemberParams`] -> [`super::PreviewsResult`]: the running apps members share with
    /// this computer (every reachable member, or the one named), each with how to reach it.
    pub const PREVIEW_LIST: &str = "mesh.preview.list";
    /// [`super::PreviewOpenParams`] -> [`super::PreviewOpen`]: a member's running app here: a
    /// stable local address forwarded to the member's preview (`cortex/preview/1`), opened in an
    /// owned browser tab (`preview:<member>/<preview_id>`).
    pub const PREVIEW_OPEN: &str = "mesh.preview.open";
    /// [`super::PreviewOpenParams`] -> `{}`: the forward closes; its tab closes.
    pub const PREVIEW_CLOSE: &str = "mesh.preview.close";
    /// [`super::FollowParams`] -> `{}`: hear a member's events of these topic prefixes (the
    /// services it shares with this computer, and `mesh.presence`), published here as they come.
    pub const FOLLOW: &str = "mesh.follow";
    /// [`super::FollowParams`] -> `{}`: stop hearing them (`topics` empty: all of that member's).
    pub const UNFOLLOW: &str = "mesh.unfollow";
    /// [`super::PresenceParams`] -> `{}`: who is here and where they point, passed to everyone
    /// looking at the same scope; never stored, at most [`super::PRESENCE_PER_SECOND`] a second
    /// per scope (more are dropped).
    pub const PRESENCE_SEND: &str = "mesh.presence.send";
    /// [`super::GuestInviteParams`] -> [`super::GuestInvite`]: a link a person outside the mesh
    /// opens in any browser through the share gateway: view or comment, until a moment.
    pub const GUEST_INVITE: &str = "mesh.guest.invite";
    /// [`super::GuestKeyParams`] -> `{}`: the link stops working (its record is retired).
    pub const GUEST_REVOKE: &str = "mesh.guest.revoke";
    /// [`super::ShareListParams`] -> [`super::GuestsResult`]: the links that work now.
    pub const GUEST_LIST: &str = "mesh.guest.list";
    /// [`super::SitePublishParams`] -> [`super::SiteResult`]: a site on the share gateway: its
    /// files (kept there, so it stays up while this computer sleeps), or a forward to a port of
    /// this computer that the gateway reaches over the mesh.
    pub const SITE_PUBLISH: &str = "mesh.site.publish";
    /// [`super::SiteParams`] -> `{}`: the site is taken off the gateway.
    pub const SITE_UNPUBLISH: &str = "mesh.site.unpublish";
    /// [`super::ImagePushParams`] -> [`super::ImagePushResult`]: a container image sent to a
    /// member (a server node): only the layers it lacks travel, as a stream; it is loaded there.
    pub const IMAGE_PUSH: &str = "mesh.image.push";
    /// [`super::FileSendParams`] -> [`super::FileSent`]: one file sent to a member as a stream
    /// (any size), under its own name: kept in the member's inbox for the call that needs it there
    /// (a picture to change), or, sent to the person there, in its received folder and told as
    /// [`super::topics::FILE_RECEIVED`].
    pub const FILE_SEND: &str = "mesh.file.send";
}

/// What a member says about itself to the whole network, signed and passed on from neighbour to
/// neighbour: how it is reached now and what it offers. Everyone that is there holds it for every
/// member that is there, so a computer is found without a server and dialed only when it is needed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// Its addresses (`ip:port`), public and local.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ips: Vec<String>,
    /// The relays it is reached through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
    /// Computers it did not know reached it directly: anyone can dial it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// A computer that is always on (the app's setting), with what the app proves that by.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server: String,
    /// The neighbours that pass its sealed packets on to it, when it cannot be dialed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
    /// The app's software id.
    #[serde(default)]
    pub software: String,
    /// What it offers ([`offers`]); the rest is on its card, asked when it is needed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<String>,
}

/// The entries of [`Contact::offers`].
pub mod offers {
    /// `model:<tag>`: it lends a model for that work.
    pub const MODEL: &str = "model:";
    /// `service:<name>`: one of its plugins shares that service.
    pub const SERVICE: &str = "service:";
    /// Its card lists projects.
    pub const PROJECTS: &str = "projects";
    /// `lent:<category>`: its plugin of that category is up and the app lends methods of it.
    pub const LENT: &str = "lent:";
    /// It shares running apps with members.
    pub const PREVIEWS: &str = "previews";
}

/// The connection kinds (ALPNs) of the mesh besides `cortex/frame/2`, `cortex/pair/3` and
/// `cortex/live/2`.
pub mod alpns {
    /// A member's view of a running app of this computer: each bidirectional stream starts with
    /// one `Req` (`preview.forward {preview_id}`, or `site.forward {site}` from the gateway), is
    /// answered with one `Res`, and then carries one TCP connection's bytes both ways. The serving
    /// side dials only `127.0.0.1:<the preview's own port>`; the asking side never names a host
    /// or a port. An app with no previews answers every stream with a refusal.
    pub const PREVIEW: &[u8] = b"cortex/preview/1";
    /// The share gateway's own connection kind (`gateway/`): an app dials it to put sites and
    /// guest links there; the gateway opens streams back on the same connection to fetch a
    /// guest's page or reach a forwarded site. Every call is authenticated by the app's key.
    pub const GATEWAY: &[u8] = b"cortex/gateway/1";
}

/// At most this many presence messages per second and scope are passed on; more are dropped.
pub const PRESENCE_PER_SECOND: u32 = 20;

/// Where a member's files arrive (`mesh.file.send`), under the home: only these and picture keys
/// may name a file in a lent picture job. Each is `<sha256>/<its own name>`, removed a day later.
pub const INBOX_DIR: &str = "mesh/inbox";

/// Where the files a member sent to the person arrive ([`FileSendParams::to_person`]), under the
/// home, as `<sha256>/<its own name>`: they stay until the app moves them away.
pub const RECEIVED_DIR: &str = "mesh/received";

pub mod topics {
    /// [`super::Changed`]: members, cards, reachability or served categories changed.
    pub const CHANGED: &str = "mesh.changed";
    /// [`super::Presence`]: someone is looking at a shared scope, and where they point. Never
    /// stored.
    pub const PRESENCE: &str = "mesh.presence";
    /// [`super::FileReceived`]: a member sent the person here a file; it is in [`super::RECEIVED_DIR`].
    pub const FILE_RECEIVED: &str = "mesh.file.received";
}

/// [`methods::SHARE_SET`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareSetParams {
    /// `<kind>:<id>` (`crate::contracts::service::SCOPE_PARAMS`).
    pub scope: String,
    /// `view` | `comment` | `edit`.
    pub role: String,
    /// The member (node id or a prefix of it); empty: every member of the network.
    #[serde(default)]
    pub member: String,
}

/// [`methods::SHARE_REVOKE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareRevokeParams {
    pub scope: String,
    /// Empty: the share to every member.
    #[serde(default)]
    pub member: String,
}

/// [`methods::SHARE_LIST`], [`methods::GUEST_LIST`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareListParams {
    /// Only this scope; empty: all.
    #[serde(default)]
    pub scope: String,
}

/// One share as it stands.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareInfo {
    pub key: String,
    pub scope: String,
    pub role: String,
    /// The member's node id; empty: every member.
    #[serde(default)]
    pub member: String,
    /// The member's name, or "Everyone on your network".
    #[serde(default)]
    pub name: String,
    /// When the person agreed to it.
    pub granted_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SharesResult {
    pub shares: Vec<ShareInfo>,
}

/// [`methods::PREVIEW_LIST`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MemberParams {
    /// One member (node id or prefix); empty: every reachable member.
    #[serde(default)]
    pub member: String,
}

/// A running app a member shares with this computer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MemberPreview {
    /// The member's node id and name.
    pub member: String,
    pub computer: String,
    pub preview_id: String,
    pub project_id: String,
    /// The project's name on the member, for a person to read.
    #[serde(default)]
    pub project: String,
    /// The service's name (`web`, `vite`).
    pub name: String,
    /// `starting` | `ready` | `failed` | `stopped` (`crate::contracts::preview::status`).
    pub status: String,
    /// This computer's role on it: `view` | `comment` | `edit`.
    pub role: String,
    /// The path to the member now: `lan` | `direct` | `relay` (a relayed first load of a
    /// development build is slow: hundreds of small requests).
    #[serde(default)]
    pub path: String,
    /// The port it answers on at the member: only for the `Host` the member's dev server
    /// expects; nothing here dials it.
    #[serde(default)]
    pub port: u16,
    /// Open here now: its local address and tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<PreviewOpen>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PreviewsResult {
    pub previews: Vec<MemberPreview>,
}

/// [`methods::PREVIEW_OPEN`], [`methods::PREVIEW_CLOSE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PreviewOpenParams {
    pub member: String,
    pub preview_id: String,
    /// Open no tab: only the address (the Design view places its own).
    #[serde(default)]
    pub no_tab: bool,
}

/// A member's running app, reachable here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PreviewOpen {
    /// `http://<project>-<port>.localhost:<fixed port>/`: stable across sessions. The first load
    /// goes through a one-time path that sets this session's cookie; other programs on this
    /// computer cannot use the address without it.
    pub url: String,
    /// The one-time path that sets the cookie and goes on to `url`: what a tab opens first (used
    /// once; `mesh.preview.open` again gives a new one).
    pub enter_url: String,
    /// The browser tab that shows it (owner `preview:<member>/<preview_id>`); absent with `no_tab`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<String>,
    /// `http://127.0.0.1:<the member's port>/` when that port was free here: for pages that name
    /// `localhost:<port>` themselves (no cookie: any program here can use it while it is open).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_url: Option<String>,
    /// `lan` | `direct` | `relay`.
    #[serde(default)]
    pub path: String,
    /// The forward's record (`(:Forward {key})`).
    pub forward: String,
}

/// [`methods::FOLLOW`], [`methods::UNFOLLOW`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FollowParams {
    pub member: String,
    /// Topic prefixes (`design.boards.`, `mesh.presence`).
    #[serde(default)]
    pub topics: Vec<String>,
}

/// [`methods::PRESENCE_SEND`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PresenceParams {
    /// What is being looked at: a board or a preview (`board:<id>`, `preview:<id>`).
    pub scope: String,
    /// The computer that holds the scope (node id); empty: this one.
    #[serde(default)]
    pub owner: String,
    /// Pointer, selection, the screen shown, "follow me": the window's own shape, passed as is
    /// (at most 4 KB).
    #[serde(default)]
    pub data: Value,
}

/// [`topics::PRESENCE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Presence {
    pub scope: String,
    /// Who: node id and name (a guest: `guest:<link key prefix>` and the name it gave).
    pub node: String,
    pub name: String,
    #[serde(default)]
    pub data: Value,
    pub at_ms: u64,
}

/// [`methods::GUEST_INVITE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GuestInviteParams {
    /// `board:<id>`, or `site:<name>` for a published build.
    pub scope: String,
    /// `view` | `comment`.
    pub role: String,
    /// When the link stops working.
    pub until_ms: u64,
    /// The read method that serves the scope's page and its files
    /// (`crate::contracts::service::PAGE_READ`); empty for a site (the gateway keeps its files).
    #[serde(default)]
    pub page: String,
    /// What the person calls the link ("for the printer"), at most 80 characters; empty: no name.
    /// A guest's calls carry it as `caller.name`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// A guest link, once: its token is not kept here (only its hash), so the link is copied now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GuestInvite {
    /// The record's key (the token's hash), for `mesh.guest.revoke`.
    pub key: String,
    /// `https://g-<token>.<gateway domain>/`.
    pub link: String,
    pub until_ms: u64,
}

/// [`methods::GUEST_REVOKE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GuestKeyParams {
    pub key: String,
}

/// A guest link that works now (without its token).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GuestInfo {
    pub key: String,
    pub scope: String,
    pub role: String,
    pub until_ms: u64,
    pub created_ms: u64,
    /// The link's name ([`GuestInviteParams::name`]); empty: none.
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GuestsResult {
    pub guests: Vec<GuestInfo>,
}

/// [`methods::SITE_PUBLISH`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SitePublishParams {
    /// The gateway's node id; empty: the one in the mesh plugin's configuration (`gateway`).
    #[serde(default)]
    pub gateway: String,
    /// The site's name: its address is `https://<site>.<gateway domain>`.
    pub site: String,
    /// A built static site: every file under this folder, kept at the gateway by content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// A running server of this computer: the gateway forwards each request to this port here
    /// (`127.0.0.1` only), over the mesh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Who may see it, in the publish gate's format (`crate::contracts::publish::Access` with the
    /// secrets already turned into what the gate checks): [`SiteAccess`].
    #[serde(default)]
    pub access: SiteAccess,
}

/// Who may see a site at the gateway: the same rules as the publish gate.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SiteAccess {
    /// `anyone` | `password` | `invited` | `mesh` (refused at a public gateway).
    #[serde(default)]
    pub mode: String,
    /// For `password`: the Argon2id hash in PHC form (never the password).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<String>,
    /// For `invited`: the site's HMAC key (hex), which signs invitation links
    /// `/_cx/invite/<id>.<until_ms>.<hmac(invite|<id>|<until_ms>)>`, and the ids taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub revoked: Vec<String>,
}

/// [`methods::SITE_UNPUBLISH`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SiteParams {
    #[serde(default)]
    pub gateway: String,
    pub site: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SiteResult {
    pub url: String,
    /// Files the gateway already had (not sent again), and files sent.
    #[serde(default)]
    pub kept: u32,
    #[serde(default)]
    pub sent: u32,
}

/// [`methods::IMAGE_PUSH`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ImagePushParams {
    pub member: String,
    /// A local image (`name:tag` or an id).
    pub image_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ImagePushResult {
    /// The member had the image already: nothing travelled.
    #[serde(default)]
    pub present: bool,
    /// Layers sent, and layers the member already had (filled in from its own images).
    pub sent_layers: u32,
    pub kept_layers: u32,
    pub sent_bytes: u64,
}

/// [`methods::FILE_SEND`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FileSendParams {
    pub member: String,
    /// An absolute path on this computer.
    pub path: String,
    /// For the person at the member, not for a call: it lands in the member's [`RECEIVED_DIR`] and
    /// the member tells its app ([`topics::FILE_RECEIVED`]). A member on a version before 3.2
    /// keeps it in its inbox and tells nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub to_person: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FileSent {
    /// Where it is on the member (under its [`INBOX_DIR`], or its [`RECEIVED_DIR`] for the person).
    pub path: String,
    pub bytes: u64,
}

/// [`topics::FILE_RECEIVED`]: a file a member sent to the person here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FileReceived {
    /// The member that sent it (node id), and its name.
    pub member: String,
    #[serde(default)]
    pub member_name: String,
    /// The file's own name, as it is kept.
    pub name: String,
    /// Where it is on this computer (under [`RECEIVED_DIR`]).
    pub path: String,
    pub bytes: u64,
}

/// What a member may do for this cortex. Deny by default: a member with no grant can only be seen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Member {
    /// The node's public key, hex.
    pub node: String,
    pub name: String,
    pub added_ms: u64,
    /// The member that added this one (hex), `self` for the first.
    #[serde(default)]
    pub by: String,
    /// The last addresses the member was reached at (a relay URL, direct addresses), to dial it
    /// without a lookup.
    #[serde(default)]
    pub addrs: Vec<String>,
    /// Another app of this person on this machine (same user, found in the shared local folder):
    /// trusted without pairing while it runs, never written to the membership log.
    #[serde(default)]
    pub local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MembersResult {
    pub members: Vec<Member>,
}

/// The facts a node tells the others about itself: what its plugins already report, nothing typed
/// by hand.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Card {
    pub node: String,
    pub name: String,
    /// The app's software id as it declares it, and its version.
    pub software: String,
    pub version: String,
    /// The app's name for people, as it declares it (empty from a member that predates it).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    /// The mesh standard (this SDK's version) the member runs; empty from a member before it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub standard: String,
    /// The flows (ways of working) this computer runs, as the app declares them.
    #[serde(default)]
    pub flows: Vec<String>,
    pub chip: String,
    pub memory_bytes: u64,
    pub cpu_cores: u32,
    pub gpu_cores: u32,
    pub os_version: String,
    #[serde(default)]
    pub free_memory_bytes: u64,
    #[serde(default)]
    pub on_mains: bool,
    /// A person is working in the app here (a foreground session ran recently).
    #[serde(default)]
    pub user_active: bool,
    /// The models this computer lends, each with its model and variant, tags, context, free slots
    /// and speed. As many as the app serving them lends, with any tags: the standard sets no
    /// number and no names, and a computer that does not know a model's tags leaves it alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelCard>,
    /// Models of this app that another app on this computer runs for it, because that app serves
    /// their tags first ([`Card::sharing_priority`]). This app uses them and does not
    /// lend them; a model server reads this to know what the apps on its computer need.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<UsedModel>,
    /// How early this app serves models on its computer, said by the app itself: the highest
    /// serves first, and none at all comes last. An app hands a tag over to an app of a higher
    /// priority that serves the tag on the same computer: it stops its own model for that tag,
    /// uses the other app's, and stops lending it. Equal priorities hand nothing over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing_priority: Option<u32>,
    /// This computer's GPUs with their readings (an app that serves models fills it; others leave it
    /// empty). The cluster view adds them up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpus: Vec<GpuCard>,
    /// What this computer's model server serves now, added up (an app that serves models).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serving: Option<ServingCard>,
    /// Every plugin, with the hash of its live data (prompts, skills, texts), so a lender's plugin
    /// is known to behave exactly as the borrower's.
    #[serde(default)]
    pub plugins: Vec<PluginCard>,
    /// The services this computer shares (`crate::contracts::service`), their methods by name.
    #[serde(default)]
    pub services: Vec<ServiceCard>,
    /// Language plugins present, with the version of the language's toolchain when known.
    #[serde(default)]
    pub languages: Vec<LanguageCard>,
    #[serde(default)]
    pub docker: bool,
    /// Sessions running here now, and agents.
    #[serde(default)]
    pub sessions_running: u32,
    #[serde(default)]
    pub agents_running: u32,
    /// The agents scheduler's measured limit.
    #[serde(default)]
    pub agent_limit: u32,
    /// Projects known here by repository identity (the root commit's hash), so work lands where
    /// its code already is.
    #[serde(default)]
    pub repositories: Vec<String>,
    /// The projects open here, worked on here from any computer.
    #[serde(default)]
    pub projects: Vec<ProjectCard>,
    pub updated_ms: u64,
}

/// A model an app uses and another app on its computer runs for it ([`Card::uses`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct UsedModel {
    pub model_id: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// This app still has it in memory (it is finishing a call before it stops its model).
    #[serde(default)]
    pub loaded: bool,
    /// The context the app needs from whoever serves this model (tokens): the serving app runs the
    /// biggest any app asks for. 0: none stated.
    #[serde(default)]
    pub ctx_needed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ProjectCard {
    pub id: String,
    pub name: String,
    /// The project's description from its memory (empty until it is written).
    #[serde(default)]
    pub description: String,
    pub created_ms: u64,
    /// The flows that work in it.
    #[serde(default)]
    pub flows: Vec<String>,
}

/// A project of the network and the computer it lives on.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct NetworkProject {
    #[serde(flatten)]
    pub project: ProjectCard,
    /// The computer (hex); empty: this one.
    pub node: String,
    pub computer: String,
    /// The computer is connected now (always true for this one's).
    pub reachable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ProjectsResult {
    pub projects: Vec<NetworkProject>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Link {
    /// `http://127.0.0.1:<port>`: the member's frame, reached over the mesh.
    pub url: String,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ModelCard {
    /// The model's name on its computer, unique there: a call to that computer for this model
    /// carries it as `plugin` in its params ([`crate::contracts::model::PLUGIN_PARAM`]).
    pub plugin: String,
    pub model_id: String,
    /// `medium` | `small` | the engine's own variant name.
    pub variant: String,
    pub family: String,
    /// The work the model is for ([`crate::contracts::model::ModelInfo::tags`]).
    #[serde(default)]
    pub tags: Vec<String>,
    pub ctx_total: u32,
    /// The context the app needs from whoever serves this model (tokens): the serving app runs the
    /// biggest any app asks for. 0: none stated.
    #[serde(default)]
    pub ctx_needed: u32,
    pub slots: u32,
    pub slots_busy: u32,
    /// Slots running a request a person waits for.
    #[serde(default)]
    pub busy_foreground: u32,
    pub queued: u32,
    /// Measured decode speed, tokens per second (0 when not measured yet).
    #[serde(default)]
    pub tok_s: f64,
    /// Measured prompt reading speed, tokens per second (0 when not measured yet).
    #[serde(default)]
    pub prefill_tok_s: f64,
    /// How long the model took to load the last time it did, milliseconds (0 when not measured yet).
    #[serde(default)]
    pub load_ms: f64,
    /// The model is in memory now ([`crate::contracts::model::SlotsResult::loaded`]).
    #[serde(default)]
    pub loaded: bool,
    /// `chat` | `embed` | `extract` (empty: chat).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// The engine plugin serving it, and the recipe (an app that serves lanes).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recipe: String,
    /// The GPU's index it runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<u32>,
    /// Tokens served (prompt + generated) in the last hour.
    #[serde(default)]
    pub tokens_hour: u64,
}

/// A GPU on a card (`serve::Gpu`, the readings the cluster view needs).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GpuCard {
    pub index: u32,
    pub name: String,
    /// `metal` | `cuda` | `vulkan`.
    pub backend: String,
    pub memory_bytes: u64,
    #[serde(default)]
    pub used_bytes: u64,
    #[serde(default)]
    pub util: f64,
    #[serde(default)]
    pub power_w: f64,
    #[serde(default)]
    pub unified: bool,
}

/// A model server's throughput now, on its card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ServingCard {
    pub tok_s: f64,
    #[serde(default)]
    pub prefill_tok_s: f64,
    pub tokens_hour: u64,
    #[serde(default)]
    pub tokens_day: u64,
    #[serde(default)]
    pub requests_min: f64,
    #[serde(default)]
    pub ttft_ms: f64,
    #[serde(default)]
    pub lanes_serving: u32,
    #[serde(default)]
    pub lanes_loading: u32,
    #[serde(default)]
    pub lanes_failed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PluginCard {
    pub id: String,
    pub category: String,
    pub version: String,
    /// SHA-256 over the plugin's live data folder (empty when it has none).
    #[serde(default)]
    pub data_hash: String,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LanguageCard {
    pub id: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Peer {
    pub member: Member,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    pub reachable: bool,
    /// `lan` (direct, a private address) | `direct` | `passed` (through a neighbour of both) |
    /// `relay` | `` (not connected: it is dialed when it is needed).
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub rtt_ms: u32,
    /// The software it runs, also of a member whose card is not held here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub software: String,
    /// Categories this node borrows from the member now.
    #[serde(default)]
    pub serving: Vec<String>,
    /// The computer the member runs on: its machine key in the membership log (every app of one
    /// computer has the same), empty when the log names none for it (a member whose log entry predates machine keys).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub computer: String,
}

/// What `mesh.peers` is asked for ([`methods::PEERS`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PeersParams {
    /// Only members that offer one of these ([`offers`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<String>,
    /// Only members that run one of these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub software: Vec<String>,
    /// This many of the nearest that answer; 0: all of them.
    #[serde(default)]
    pub nearest: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PeersResult {
    pub peers: Vec<Peer>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MeshStatus {
    pub node: String,
    pub name: String,
    /// The addresses this node can be reached at now.
    #[serde(default)]
    pub addrs: Vec<String>,
    pub members: u32,
    pub reachable: u32,
    /// The network this computer is on (absent: on none, or alone in one it started).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    /// An invitation is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<PairCode>,
    /// Categories borrowed from members as a whole (this computer has no model of its own):
    /// category -> node.
    #[serde(default)]
    pub serving: Vec<(String, String)>,
    /// Sessions whose model calls run on a member now.
    #[serde(default)]
    pub placed: Vec<Placed>,
    /// Members may use this computer's model (`mesh.lend`).
    #[serde(default = "lends_by_default")]
    pub lend: bool,
    /// The members that may work on this computer (`mesh.allow`), by node id.
    #[serde(default)]
    pub allowed: Vec<String>,
    /// A share gateway is set up for this app (the mesh plugin's `[config] gateway`): guest links
    /// and gateway sites can work (whether it answers now is another matter).
    #[serde(default)]
    pub gateway: bool,
    /// This app's models that another app on this computer serves for it now ([`Handed`]): a
    /// screen shows who serves them instead of asking this app's own model plugin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handed: Vec<Handed>,
}

/// One of this app's models handed over to an app that serves its tags first on this computer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Handed {
    /// This app's own model plugin that is stopped for it.
    pub plugin: String,
    /// Its tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The serving app's node, its software id and the model (its card's `plugin` and id).
    pub node: String,
    #[serde(default)]
    pub software: String,
    #[serde(default)]
    pub served_by: String,
    #[serde(default)]
    pub model_id: String,
}

fn lends_by_default() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LendParams {
    pub lend: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct AllowParams {
    pub node: String,
    pub allowed: bool,
}

/// A network: the computers joined together, named by the computer that started it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Network {
    /// Short id (the hash of the first membership entry).
    pub id: String,
    pub founder: String,
    pub founded_ms: u64,
    pub members: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Placed {
    pub session_id: String,
    pub node: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PairCode {
    /// Four words, typed on the other computer.
    pub code: String,
    pub expires_ms: u64,
    /// On another network the code alone cannot find this node: the full invitation carries the
    /// node's addresses too (`<code>@<ticket>`).
    #[serde(default)]
    pub invitation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PairJoinParams {
    /// The four words, or the full invitation.
    pub code: String,
    /// This node's name as the other side will see it (defaults to the computer's name).
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct NodeParams {
    pub node: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct NameParams {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CallParams {
    pub node: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Payload of [`topics::CHANGED`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Changed {
    /// `members` | `cards` | `peers` | `serving` | `placed` | `pairing`
    pub what: String,
}

/// [`methods::PLACE_END`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PlaceEndParams {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ClaimParams {
    /// The resource's kind: `model`.
    pub kind: String,
    pub session_id: String,
    /// The work the call is for: only a model with this tag takes it.
    #[serde(default)]
    pub tag: String,
    /// The tags the call accepts, best first (`["<tag>", "<other tag>"]`); empty: `[tag]`. A model
    /// counts when it has one of them, and a better-ranked tag wins before the other rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// A person waits for this use (a chat turn): it goes before the uses nobody waits for, on this
    /// computer and on a member's, and after each one that went before a waiting one the oldest of
    /// those is next. On its own computer it does not wait for agent work at all when the engine
    /// puts that behind it ([`crate::contracts::model::SlotsResult::in_arrival_order`]).
    #[serde(default)]
    pub foreground: bool,
    /// Wait until a model is free (the default). false: only a model free now (a prompt warm-up
    /// that is pointless on a busy model); the answer's `tier` is `busy` when none is.
    #[serde(default = "claim_waits")]
    pub wait: bool,
    /// The call's size in tokens (prompt, and the answer when the caller knows its cap): only a
    /// model whose conversation holds it takes the call, and it holds that much of the model's
    /// context pool while it runs (0: unknown, any model, one slot's share).
    #[serde(default)]
    pub tokens: u32,
}

/// [`methods::RESERVE`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ReserveParams {
    pub session_id: String,
    /// This computer's own models of this tag are reserved.
    #[serde(default)]
    pub tag: String,
    /// The context to keep for the session (tokens).
    #[serde(default)]
    pub tokens: u32,
    /// false: the reservation is given back.
    #[serde(default = "claim_waits")]
    pub reserve: bool,
}

fn claim_waits() -> bool {
    true
}

impl ClaimParams {
    /// The accepted tags, best first.
    pub fn accepted(&self) -> Vec<String> {
        if self.tags.is_empty() { vec![self.tag.clone()] } else { self.tags.clone() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Placement {
    /// The member whose model serves the session (hex); absent: this computer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub model_id: String,
    /// The model of that computer the call is for (its card's `ModelCard::plugin`); empty: this
    /// computer's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plugin: String,
    /// `local` (this app's own model) | `machine` (another app's on this computer) | `lan` |
    /// `remote`.
    #[serde(default)]
    pub tier: String,
    /// Why this model: `free` (the first in the claim's order that granted at once) | `turn` (none
    /// was free; this one was the first whose line came to the claim). Empty when none granted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// How long the claim waited until it was granted, milliseconds.
    #[serde(default)]
    pub waited_ms: u64,
    /// The models the claim could use, in the order they were asked, with what was known of each
    /// and what it answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
}

/// Why a model was placed where it is ([`Placement::reason`]).
pub mod reasons {
    pub const FREE: &str = "free";
    pub const TURN: &str = "turn";
}

/// What a model answers to a claim ([`Candidate::answer`], and `reason` in the answer to
/// `mesh.model.claim`; a member from before reasons says none).
pub mod answers {
    pub const GRANTED: &str = "granted";
    /// No free slot, or no room in its context pool.
    pub const FULL: &str = "full";
    /// Other uses wait for it and are before this one.
    pub const LINE: &str = "line";
    /// The computer does not serve the model now.
    pub const NOT_SERVED: &str = "not_served";
    /// The computer did not answer.
    pub const NO_ANSWER: &str = "no_answer";
    /// The wait was withdrawn.
    pub const WITHDRAWN: &str = "withdrawn";
}

/// One model a claim could use, as the claiming computer knew it when it asked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Candidate {
    /// The computer (hex); empty: this one.
    #[serde(default)]
    pub node: String,
    #[serde(default)]
    pub name: String,
    /// The model on that computer (its card's [`ModelCard::plugin`]).
    #[serde(default)]
    pub plugin: String,
    #[serde(default)]
    pub model_id: String,
    /// The claim's tag this model has, and its place in the claim's list (0 best).
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub rank: u32,
    /// How near it is: 0 this app's own model, 1 another app on this computer, 2 local network,
    /// 3 remote.
    #[serde(default)]
    pub tier: u8,
    /// The weights' size (0: not known).
    #[serde(default)]
    pub weights: u64,
    /// Tokens one conversation may hold on it (0: not known).
    #[serde(default)]
    pub window: u32,
    #[serde(default)]
    pub slots: u32,
    #[serde(default)]
    pub busy: u32,
    #[serde(default)]
    pub queued: u32,
    #[serde(default)]
    pub loaded: bool,
    /// [`ModelCard::tok_s`], [`ModelCard::prefill_tok_s`], [`ModelCard::load_ms`].
    #[serde(default)]
    pub tok_s: f64,
    #[serde(default)]
    pub prefill_tok_s: f64,
    #[serde(default)]
    pub load_ms: f64,
    /// The session's last call ran on this computer: its prompt is cached there.
    #[serde(default)]
    pub cached: bool,
    /// One of [`answers`]; empty: not asked (one before it granted), or it gave no reason.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answer: String,
}

/// A shared service on a card: its name, version and methods (the full declaration, with
/// descriptions and schemas, is asked of its computer with `mesh.services`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ServiceCard {
    pub service: String,
    pub version: u32,
    pub title: String,
    pub methods: Vec<String>,
}

/// One service offered on the network.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OfferedService {
    /// The computer that offers it, and whether it is this one or on this machine.
    pub node: String,
    pub name: String,
    pub here: bool,
    pub local: bool,
    pub reachable: bool,
    pub share: crate::contracts::service::Share,
    /// What a call from this computer may do there: `read`, and `edit`/`run` when on this machine
    /// (the provider's switches decide in the end).
    pub access: Vec<crate::contracts::service::Access>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ServicesResult {
    pub services: Vec<OfferedService>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ServiceCallParams {
    pub method: String,
    #[serde(default)]
    pub params: Value,
    /// The computer to ask; empty: this machine's provider (for `read`, any provider).
    #[serde(default)]
    pub node: String,
}
