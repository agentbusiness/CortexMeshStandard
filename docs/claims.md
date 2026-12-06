# Claims and lending

## Tags

A model carries the tags of the work it is for, as its model plugin declares them. A request
names the tags it accepts, best first (`mesh.claim {tags}`); only a model with one of them takes
it. Tag names are the apps' own: the SDK knows none. A tag missing on the wire (a peer from before
tags) is read as the receiving app's declared default tag, in one place.

## Claims

Claims are the one way a model call finds a model. Every model call asks for one slot of a model
tagged for its work (`mesh.claim`) and gives it back when the call ends (`mesh.release`), so a run
holds no model between calls. When the run is over, `mesh.place.end` gives back what it still
holds and its calls stay on this computer again.

- The computer that owns a model decides who uses it: it grants a slot while it has one free, as
  many as its model declares (`slots`), to any number of sessions from any computer. A computer
  that runs 100 slots can serve 8 calls of one other computer at once. A freed slot goes to the
  call that has waited longest; a person's call waits only for another person's.
- Every model with one of the claim's tags counts. A model's family is never a reason to pass it
  by.
- A claim that finds nothing free waits at every model it could use; the first grant wins.
- A model the claim's tags allow that another app on this computer already has loaded is used
  before this app loads its own.
- This computer comes first in every case: a free model here (this app's own, the one it hands
  its tags to, or another app's) takes the call before any other computer, whatever their sizes.
  Only when none here is free does the call go to the local network, then to remote members.
- Slots share one context pool: a call holds the tokens it states; one too big for what is free
  waits, and the calls behind it wait behind it.
- `mesh.reserve` keeps part of this computer's model for a session that leads others' work.
- Once a member grants a slot, the frame routes that session's model calls to it (`place.rs`)
  until its next claim lands elsewhere or `mesh.place.end`.

## Lending

A member may call here only what is lent: the `model` category, and the methods the app declares
it lends (its config), and the services its plugins share. `mesh.lend` switches lending off for
this computer; `mesh.allow` switches a member's work here off or on.
