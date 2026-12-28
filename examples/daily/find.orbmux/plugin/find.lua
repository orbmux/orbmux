-- Positions in the picker are Unicode code points. Lua 5.1 indexes bytes.
local function glyph_size(byte)
  if byte < 128 then return 1 end
  if byte < 224 then return 2 end
  if byte < 240 then return 3 end
  return 4
end

local function glyphs(text)
  local chars, i = {}, 1
  while i <= #text do
    local next_i = i + glyph_size(text:byte(i))
    chars[#chars + 1] = text:sub(i, next_i - 1)
    i = next_i
  end
  return chars
end

-- Prefer a literal run anywhere in the field over a scattered match.
-- Process one code point at a time so two different letters can never
-- contribute separate bytes of a single query character.
local byte, sub = string.byte, string.sub
local function match(field, query, chars, best)
  if #field < #query then return end
  if best == 2 and #field ~= #query then return end
  local text = field:lower()
  local first, wanted, pos, hits = byte(query), byte(query), 0, {}
  for i = 1, #text do
    local b = byte(text, i)
    if b < 128 or b >= 192 then pos = pos + 1 end
    if b == first and sub(text, i, i + #query - 1) == query then
      for j = 1, #chars do hits[j] = pos + j - 1 end
      return #text == #query and 1 or i == 1 and 2 or 3, hits
    end
    if best == 2 or best == 3 then return end -- Only a prefix could improve the rank.
    if b == wanted then
      local char = chars[#hits + 1]
      if b < 128 or sub(text, i, i + #char - 1) == char then
        hits[#hits + 1] = pos
        wanted = byte(chars[#hits + 1] or "")
      end
    end
  end
  if #hits == #chars then return 4, hits end
end

local states = {
  waiting_for_you = "waiting",
  ready_for_review = "review",
  turn_finished = "finished",
}

---@param t OrbPickerThread
local function row(t, index, query, chars, original)
  local address = t.execution_host .. "/" .. t.thread_id
  local project = t.workspace_name ~= "" and t.workspace_name or "Unassigned"
  local state = t.online and (t.pending_request or states[t.status] or t.status) or "offline"
  local priority = not t.online and 4 or t.status == "waiting_for_you" and 1
    or t.status == "ready_for_review" and 2 or 3
  local rank, highlights, field
  local label = t.thread_name .. " · " .. address
  local preview = { address, state .. " · " .. (t.provider or "default"), project .. " / " .. t.session_name }

  if query ~= "" then
    -- Keep private tails local to this invocation. Only the match source,
    -- never the actual text, may appear in the preview.
    local fields = {
      address, t.thread_name, project, t.session_name, t.provider or "",
      t.last_user_message or "", t.last_agent_message or "",
    }
    for k, value in ipairs(fields) do
      local score, positions = match(value, query, chars, rank)
      if score and (not rank or score < rank) then
        rank, highlights, field = score, positions, k
        if score == 1 then break end
      end
    end
    if not field then return end
    if address == original then rank = 0 end
    if field == 1 then
      label = address .. " · " .. t.thread_name
    elseif field > 5 then
      highlights = nil
      preview[4] = field == 6 and "Matched user message" or "Matched agent message"
    elseif field ~= 2 then
      label = fields[field] .. " · " .. label
    end
  end
  return {
    index = index, label = label, highlights = highlights, preview = preview,
    rank = rank or 0, field = field, priority = priority,
  }
end

local function items(threads, original)
  local query = original:lower()
  local chars, rows = glyphs(query), {}
  for index, thread in ipairs(threads) do
    local result = row(thread, index, query, chars, original)
    if result then rows[#rows + 1] = result end
  end
  -- Keep the host snapshot index intact. The address breaks ties even
  -- when a refresh reorders equally named rows from different hosts.
  table.sort(rows, function(a, b)
    if a.rank ~= b.rank then return a.rank < b.rank end
    if a.field ~= b.field then return a.field < b.field end
    if a.priority ~= b.priority then return a.priority < b.priority end
    return a.preview[1] < b.preview[1]
  end)
  for _, result in ipairs(rows) do
    result.rank, result.field, result.priority = nil, nil, nil
  end
  return rows
end

orb.command("Find", function()
  orb.ui.thread_picker({ title = "Find · Visible threads", items = items })
end, { desc = "Find visible threads by name, project, agent or address" })
