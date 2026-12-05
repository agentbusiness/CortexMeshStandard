# Claims, lending and placement

## Tags

A model carries the tags of the work it is for, as its model plugin declares them. A request
names the tags it accepts, best first (`mesh.claim {tags}`); only a model with one of them takes
it. Tag names are the apps' own: the SDK knows none. A tag missing on the wire (a peer from before
tags) is read as the receiving app's declared default tag, in one place.

## Claims

Every model call claims the best free model in the network tagged for its work (`mesh.claim`) and
gives it back when the call ends (`mesh.release`), so a run holds no model between calls.

- Each computer decides who uses its own model next: one call per slot, and a freed slot goes to
  the call that has waited longest. A person's call waits only for another person's.
- A claim that finds nothing free waits at every model it could use; the first grant wins.
- A model the claim's tags allow that another app on this computer already has loaded is used
  before this app loads its own.
- This computer comes first in every case: a free model here (this app's own, the one it hands
  its tags to, or another app's) takes the call before any other computer, whatever their sizes.
  Only when none here is free does the call go to the local network, then to remote members.
- Slots share one context pool: a call holds the tokens it states; one too big for what is free
  waits, and the calls behind it wait behind it.
- `mesh.reserve` keeps part of this computer's model for a session that leads others' work.

## Lending

A member may call here only what is lent: the `model` category, and the methods the app declares
it lends (its config), and the services its plugins share. `mesh.lend` switches lending off for
this computer; `mesh.allow` switches a member's work here off or on.

## Placement

`mesh.place` decides once where a session's model calls run: the nearest free model of the
session's tag (this computer, the local network, remote members), then among equally near ones
the strongest, then the faster one. The frame routes the session's calls there until
`mesh.place.end`.
