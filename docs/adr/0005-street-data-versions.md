---
status: accepted
---

# Street data is imported once per version and never silently changes

Streets come from current OpenStreetMap data, imported through a one-time import (not live queries) and stored in our own database. Each import creates a new street data version of the municipality. An area layout belongs to the version it was drawn on, and a re-import never changes existing versions, layouts or collections. This keeps progress and snapshots stable when OpenStreetMap changes; the price is that layouts are not carried over automatically to newer versions. For imports of layouts across versions, changed pieces are shown to the admin for review (PRD FR-1a).
