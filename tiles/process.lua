-- Tilemaker profile of the PaSaGo base map: streets and parks only.
-- The pieces with their status are not part of the tiles; the app draws them
-- on top from its own data.

function node_function()
end

function way_function()
  local highway = Find("highway")
  if highway ~= "" then
    Layer("transportation", false)
    Attribute("class", highway)
    local name = Find("name")
    if name ~= "" then
      Attribute("name", name)
    end
    return
  end
  if Find("leisure") == "park" and IsClosed() then
    Layer("park", true)
    local name = Find("name")
    if name ~= "" then
      Attribute("name", name)
    end
  end
end
