-- These helpers are the sole holders of the backing tables. In particular
-- the second return from pairs and ipairs must always be the readonly view.
local wrap, read, delete = ...
local kind, show, step, expand, concat = type, tostring, next, unpack, table.concat
local function backing(t)
  if kind(t) == "userdata" and t ~= delete then return read(t) end
  return t
end
local function freeze(v)
  if kind(v) ~= "table" then return v end
  for k, item in step, v do v[k] = freeze(item) end
  return wrap(v)
end

function type(v)
  if kind(v) == "userdata" and v ~= delete then return "table" end
  return kind(v)
end
function tostring(v)
  if kind(v) == "userdata" then return v == delete and "<delete>" or "<table>" end
  return show(v)
end
function next(t, k) return step(backing(t), k) end
function pairs(t) return next, t, nil end
local function index(t, i)
  local v = t[i + 1]
  if v ~= nil then return i + 1, v end
end
function ipairs(t) return index, t, 0 end
function unpack(t, ...) return expand(backing(t), ...) end
function table.concat(t, ...) return concat(backing(t), ...) end

orb = { storage = { workspace = { DELETE = delete }, daemon = { DELETE = delete } } }

local function single(...)
  assert(select("#", ...) <= 1)
  return ...
end
local function invoke(resolver, context)
  local count = 0
  local function plain(v, depth)
    count = count + 1
    assert(count <= 256 and depth <= 8)
    if type(v) ~= "table" then return v end
    local out = {}
    for key, item in pairs(v) do out[key] = plain(item, depth + 1) end
    return out
  end
  return plain(single(resolver(freeze(context))), 0)
end
return freeze, invoke
