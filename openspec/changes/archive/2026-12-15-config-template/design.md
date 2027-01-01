## Context

`Config` is deserialized with serde defaults. Options are documented in the README.

## Goals / Non-Goals

**Goals:** one place that lists every option, installed on a new Mac, and kept honest by a test.

**Non-Goals:** migrating or merging an existing config, and reloading the config while running.

## Decisions

- **Everything commented out.** The seeded file then behaves exactly like having no file, and the user uncomments what they want. Active defaults would freeze today's defaults into every user's file.
- **Test against the template.** It uncomments every `# key = value` line (and section headers) and parses the result with `config::parse`. It also checks that each field name of `Config`, `FontConfig` and `NotifyConfig` appears in the template. Field names are listed in the test, so a new field fails until both the list and the template are updated.
- **Seeding in `bundle.sh`**, not in the app. The app must not create files (spec: "no file is created").
