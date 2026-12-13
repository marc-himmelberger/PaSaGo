---
status: accepted
---

# State is derived from an operation log ordered by the server

Every action (GPS marking, manual marking, mark area as collected, undo) is a small, uniquely identified, repeatable operation. Clients send operations, also after offline phases; the server puts them in a fixed order and distributes them. The map state is derived from the log. This fits history, the action log, undo ("only pieces still in the state the action created") and the conflict rule "Collected wins over Open". Storing only the current state would make history and undo hard to add later.
