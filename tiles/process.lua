-- Tilemaker profile of the PaSaGo base map, in the spirit of a topographic map: few, clear
-- features that help orientation (buildings, roads by class, water, woods, trees, place names).
-- Small ways (service roads, tracks, footpaths) are in the tiles with their own class so the
-- style decides from which zoom they show; parking aisles, driveways and the like are dropped.
-- The pieces with their status are not part of the tiles; the app draws them on top from its own data.
-- Data (c) OpenStreetMap contributors (ODbL).

-- Roads: tile minzoom per highway class (the style may start later). Not listed = not drawn.
local road_classes = {
  motorway = { "motorway", 8 }, motorway_link = { "motorway", 11 },
  trunk = { "trunk", 8 }, trunk_link = { "trunk", 11 },
  primary = { "primary", 8 }, primary_link = { "primary", 11 },
  secondary = { "secondary", 9 }, secondary_link = { "secondary", 12 },
  tertiary = { "tertiary", 10 }, tertiary_link = { "tertiary", 12 },
  unclassified = { "minor", 11 }, residential = { "minor", 12 }, living_street = { "minor", 13 },
  pedestrian = { "pedestrian", 13 },
  track = { "track", 14 },
  footway = { "path", 14 }, path = { "path", 14 }, cycleway = { "path", 14 }, steps = { "path", 14 },
}

function node_function()
  local place = Find("place")
  if place == "city" or place == "town" or place == "village" or place == "hamlet"
      or place == "suburb" or place == "neighbourhood" then
    local name = Find("name")
    if name ~= "" then
      Layer("place", false)
      Attribute("class", place)
      Attribute("name", name)
    end
    return
  end
  local natural = Find("natural")
  if natural == "tree" then
    Layer("tree", false)
    return
  end
  if natural == "peak" then
    local ele = Find("ele")
    if ele ~= "" then
      Layer("spot_height", false)
      Attribute("ele", ele)
    end
  end
end

function way_function()
  local highway = Find("highway")
  if highway ~= "" then
    local c = road_classes[highway]
    if c == nil then return end
    -- Footpaths marked private or without public access are not orientation.
    local access = Find("access")
    if c[1] == "path" and (access == "private" or access == "no") then return end
    -- Sidewalks and crossings run along streets that are drawn anyway.
    local footway = Find("footway")
    if c[1] == "path" and (footway == "sidewalk" or footway == "crossing") then return end
    if highway == "pedestrian" and IsClosed() and Find("area") == "yes" then return end
    Layer("transportation", false)
    MinZoom(c[2])
    Attribute("class", c[1])
    local name = Find("name")
    if name ~= "" then Attribute("name", name) end
    local bridge = Find("bridge")
    local tunnel = Find("tunnel")
    if bridge ~= "" and bridge ~= "no" then
      Attribute("brunnel", "bridge")
    elseif tunnel ~= "" and tunnel ~= "no" then
      Attribute("brunnel", "tunnel")
    end
    return
  end

  local waterway = Find("waterway")
  if waterway == "river" or waterway == "canal" or waterway == "stream" then
    Layer("waterway", false)
    Attribute("class", waterway)
    if waterway == "stream" then MinZoom(13) end
    return
  end

  if not IsClosed() then return end

  if Find("building") ~= "" then
    Layer("building", true)
    MinZoom(13)
    return
  end

  local natural = Find("natural")
  local landuse = Find("landuse")
  local leisure = Find("leisure")
  if natural == "water" or landuse == "reservoir" or landuse == "basin" then
    Layer("water", true)
    return
  end
  if natural == "wood" or landuse == "forest" then
    Layer("landuse", true)
    MinZoom(9)
    Attribute("class", "wood")
    return
  end
  if leisure == "park" or leisure == "garden" or leisure == "playground" or leisure == "pitch"
      or landuse == "cemetery" or landuse == "recreation_ground" or landuse == "village_green" then
    Layer("landuse", true)
    MinZoom(12)
    Attribute("class", "park")
  end
end
