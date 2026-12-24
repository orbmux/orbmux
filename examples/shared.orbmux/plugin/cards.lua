-- Open with :Plug storage cards.lua board PROFILE, or use the "calendar"
-- view with a separate daemon-wide grant. Orbmux owns all credentials.
local function define(name, db, rows)
  orb.view.define(name, function()
    local buf = orb.buf.get_or_create(name, { editable = false })
    local cards = {}
    local open_only, notice = false, nil

    -- Each watch starts with the current snapshot. The host redraws this
    -- view on changes and cancels its watches when the view closes.
    for _, row in ipairs(rows) do
      local card = {}
      cards[row.key] = card
      local stop, reason = db.watch(row.key, function(value, meta)
        card.done, card.meta = value, meta
      end)
      if not stop then notice = reason end
    end

    local function save(key, remove)
      local card = cards[key]
      local meta = card and card.meta
      if not meta or meta.status == "loading" or meta.status == "unavailable" then
        notice = "Select a current card before editing"
        return
      end
      if meta.blocked then
        notice = "Review blocked edits with orbmux plug storage-queue list"
        return
      end
      -- While disconnected the revision remains the last confirmed one.
      -- Each local edit is applied to the displayed pending value.
      if not meta.fresh and not meta.offline then
        notice = "Wait for a current copy before editing"
        return
      end
      local result
      if remove then
        result = db.delete(key, meta.revision)
      else
        result = db.set(key, not card.done, meta.revision)
      end
      if result.status == "committed" or result.status == "pending" then
        notice = nil
      elseif result.status == "conflict" then
        notice = "Changed elsewhere. Review before retrying."
      else
        notice = result.error
      end
      -- Both committed and pending writes update this view's copy.
      card.done, card.meta = db.get(key)
    end

    local function map(key, desc, fn)
      orb.keymap.set(key, fn, { buffer = buf, desc = desc })
    end
    map("x", "Toggle", function(ctx) save(ctx.selected, false) end)
    map("d", "Reset", function(ctx) save(ctx.selected, true) end)
    map("r", "Refresh", function()
      notice = nil
      for key, card in pairs(cards) do
        card.done, card.meta = db.get(key)
      end
    end)

    -- Only the values are shared. Navigation uses the visible regions of
    -- this pane, with stable IDs even when filtering moves a row.
    local hint = "x toggle   d reset   r refresh"
    if #rows > 1 then
      local function move(ctx, step)
        for i, region in ipairs(ctx.regions) do
          if region.id == ctx.selected then
            return ctx.regions[(i - 1 + step) % #ctx.regions + 1].id
          end
        end
        if ctx.regions[1] then return ctx.regions[1].id end
      end
      map("j", "Next", function(ctx) return move(ctx, 1) end)
      map("k", "Previous", function(ctx) return move(ctx, -1) end)
      map("f", "Filter open cards", function() open_only = not open_only end)
      hint = "j/k move   f filter   " .. hint
    end

    return buf, { regions = function(c)
      local count = 0
      for _, row in ipairs(rows) do
        local card = cards[row.key]
        if not open_only or not card.done then
          count = count + 1
          local selected = c:region(row.key, count, 1, c.width, 1)
          local state = card.done and "[x]" or "[ ]"
          -- In a renderer get() reads only the cache. It can mark the last
          -- copy stale while a refresh is still in progress.
          local _, current = db.get(row.key)
          local label = "loading"
          if card.meta and card.meta.status ~= "loading" then
            label = "r" .. card.meta.revision
            if card.meta.blocked then
              label = label .. " · blocked"
            elseif (card.meta.pending or 0) > 0 then
              label = label .. " · pending " .. card.meta.pending
            end
            if not current.fresh then label = label .. " · stale" end
          end
          c:text(count, 1, (selected and "> " or "  ") .. state .. " " .. row.title .. " · " .. label, "Title")
        end
      end
      if open_only then c:text(count + 1, 1, "Open only · " .. count .. "/" .. #rows) end
      c:text(count + 2, 1, hint)
      if notice then c:text(count + 3, 1, notice) end
    end }
  end)
end

define("board", {
  watch = orb.storage.workspace.watch,
  get = orb.storage.workspace.get,
  set = orb.storage.workspace.set,
  delete = orb.storage.workspace.delete,
}, {
  { key = "reviewed", title = "Review changes" },
  { key = "tested", title = "Run tests" },
})
define("calendar", {
  watch = orb.storage.daemon.watch,
  get = orb.storage.daemon.get,
  set = orb.storage.daemon.set,
  delete = orb.storage.daemon.delete,
}, {
  { key = "weekends", title = "Show weekends" },
})
