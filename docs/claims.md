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
  that runs 100 slots can serve 8 calls of one other computer at once.
- A freed slot goes to the next call of the model's line: the calls a person waits for
  (`foreground`), this computer's and the members' alike, before the others, each by when it began
  to wait. After a person's call that went before a waiting one, the oldest of those is next, so
  neither side waits for ever. A member from before `foreground` travelled counts as background.
- A person's call on their own computer is granted at once when the engine puts a person's request
  before the work it runs. An engine that answers in arrival order says so in its slots
  (`in_arrival_order`): the call then needs a free slot like any other, and goes to the next model
  when there is none.
- Every model with one of the claim's tags counts. A model's family is never a reason to pass it
  by.
- A claim asks this computer and the members connected to it first. When none is free it asks others
  whose contact says they lend for the tag, the nearest first, 6 at a time and at most 18.
- A claim that finds nothing free waits at every model it could use; the first grant wins. Where
  many lend, it waits at the best 6 and looks for a free one elsewhere every 10 seconds, keeping its
  place in time.
- A model the claim's tags allow that another app on this computer already has loaded is used
  before this app loads its own.
- This computer comes first in every case: a free model here (this app's own, the one it hands
  its tags to, or another app's) takes the call before any other computer, whatever their sizes.
  Only when none here is free does the call go to the local network, then to remote members.
- The order among the models is one function (`claims::order`): the better tag, the nearer, the
  stronger, the one that holds the prompt, the faster. A card carries what is measured of each
  model: writing speed (`tok_s`), reading speed (`prefill_tok_s`) and load time (`load_ms`), 0 when
  not measured. Speeds and load time order nothing but the last tie.
- A placement says why (`reason`: `free` or `turn`), how long the claim waited (`waited_ms`) and
  which models it could use, in order, with what each answered (`candidates`).
- Slots share one context pool: a call holds the tokens it states; one too big for what is free
  waits, and the calls behind it wait behind it.
- `mesh.reserve` keeps part of this computer's model for a session that leads others' work.
- Once a member grants a slot, the frame routes that session's model calls to it (`place.rs`)
  until its next claim lands elsewhere or `mesh.place.end`.

## Lending

A member may call here only what is lent: the `model` category, and the methods the app declares
it lends (its config), and the services its plugins share. `mesh.lend` switches lending off for
this computer; `mesh.allow` switches a member's work here off or on.
