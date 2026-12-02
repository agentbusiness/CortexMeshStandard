# Shared services

A plugin shares a service by declaring it (`<category>.shares`, `service::Share`): its methods,
each with a verb (`read`, `list`, `get`, `edit`, `run`) and an audience (`apps` on the mesh, or
`peers` that share the same service). Sharing is always on; there is nothing to set.

- A member's call is taken when its method is declared and its verb is allowed for where the
  member is: `read` from anywhere; `edit` and `run` only from an app on this computer, or on a
  scope the person shared with that member explicitly, by its role there.
- The mesh stamps who asked into the params as `caller`.
- `cortex-service-kit` is the caller's side: find the provider, `run` or `read`, and the text a
  model reads from the answer.
- Events of shared services reach the apps that call them through `mesh.events`.
