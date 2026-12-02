# Handover

Several apps on one computer share its GPU. Each app states its own sharing priority on its card;
no app knows another by name.

When an app of a higher priority runs on this computer and its card lists a model with every tag
of one of this app's models, that app serves those tags here. This app then:

- uses the other app's model in place of its own (tier 0 for its claims);
- stops lending its own model, which moves from its card's `models` to `uses`;
- stops its own model once it has finished what it runs (the frame stops the category's plugin
  while the mesh's handover client is connected).

When the other app goes or stops serving the tags, this app serves them again itself. Equal
priorities hand nothing over. An app that cannot stop its own model declares `hands_over: false`
and keeps serving and lending it.

`MeshStatus.handed` lists, per handed-over tag, the node, software and model that serves it here,
so a settings page shows who serves its model instead of calling a model it does not run.
