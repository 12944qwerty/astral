local t = astral.i18n.t

local BELL = "you_bar_notifications_button"
local RECENT_KEY = "recent"
local RECENT_KEPT = 10
local RECENT_SHOWN = 3
local SECTION_SHOWN = 10
local RESULT_LIMIT = 30
local SCAN_LIMIT = 200
-- Work is split across timer ticks so no call runs past astral's
-- 200,000-instruction budget, even on accounts with thousands of channels.
local CHUNK = 400
local GUILDS_PER_TICK = 2
local DIRECT_MESSAGES = "00000000000000000000:"
-- Discord's BACKGROUND_MOD_SUBTLE: a faint highlight that reads on every theme.
local ROW_BACKGROUND = "#1F97979F"
local ROW_SPACING = 4
local BADGE_BACKGROUND = 0xFFF23F43
local BADGE_TEXT = 0xFFFFFFFF
local TEXT_TYPES = { [0] = true, [5] = true, [15] = true, [16] = true }
local VOICE_TYPES = { [2] = true, [13] = true }
local DM_TYPES = { [1] = true, [3] = true }
local CATEGORY = 4
local PREFIXES = { ["#"] = "text", ["!"] = "voice", ["@"] = "dm", ["*"] = "guild" }
local CDN = "https://cdn.discordapp.com"
local VIEW_CHANNEL = 1024
local ICON_SIZE = 20
-- Discord's own channel icons (`ic_mana_<name>`) by channel type, with the
-- private and age-restricted variants Discord's channel list draws.
local CHANNEL_ICONS = {
	[0] = { "text", "text_lock", "text_warning" },
	[2] = { "voice_normal", "voice_lock", "voice_warning" },
	[5] = { "announcements", "announcements_lock", "announcements_warning" },
	[13] = { "stage", "stage_lock", "stage" },
	[15] = { "forum", "forum_lock", "forum_warning" },
	[16] = { "image", "image_lock", "image_warning" },
}
-- Ranking by kind once two letters are typed: DMs, then channels, then
-- servers, unless a server matches much better.
local KIND_BONUS = { dm = 800, text = 0, voice = 0, guild = -800 }
local REINDEX = {
	CHANNEL_CREATE = true,
	CHANNEL_UPDATE = true,
	CHANNEL_DELETE = true,
	GUILD_CREATE = true,
	GUILD_UPDATE = true,
	GUILD_DELETE = true,
}

local function new_index()
	return { entries = {}, by_id = {}, first_channel = {}, channels_of = {}, dms = {} }
end

local index = new_index()
local indexed = false
local build_generation = 0
local ready_generation = 0
local mentions = {}
local read_up_to = {}
local last_message = {}
local unread = {}
-- What Discord's channel list says: true for a row labelled unread, false
-- for one drawn as read, nil when the row hasn't been seen since it changed.
local listed_unread = {}
local recent = astral.storage.get(RECENT_KEY, {})
if type(recent) != "table" then
	recent = {}
end
local open_view = nil

local function refresh_view()
	if open_view then
		open_view.refresh()
	end
end

-- Runs `each` over `list` a chunk per timer tick, so a large account never
-- runs past a call's instruction budget. Stops when `alive()` turns false.
local function in_chunks(list, size, each, alive, done)
	local position = 1
	local function step()
		if not alive() then
			return
		end
		local last = math.min(position + size - 1, #list)
		for at = position, last do
			each(list[at])
		end
		position = last + 1
		if position <= #list then
			astral.time.after(1, step)
		elseif done then
			done()
		end
	end
	step()
end

-- Names ----------------------------------------------------------------------

local function user_name(user)
	if type(user) == "string" then
		user = astral.discord.user(user)
	end
	if type(user) != "table" then
		return nil
	end
	local name = user.global_name
	if type(name) != "string" or name == "" then
		name = user.username
	end
	return type(name) == "string" and name != "" and name or nil
end

local function dm_name(channel)
	if type(channel.name) == "string" and channel.name != "" then
		return channel.name
	end
	local names = {}
	for _, recipient in ipairs(channel.recipients or {}) do
		names[#names + 1] = user_name(recipient)
	end
	if #names == 0 then
		for _, id in ipairs(channel.recipient_ids or {}) do
			names[#names + 1] = user_name(id)
		end
	end
	return #names > 0 and table.concat(names, ", ") or nil
end

local function kind_of(channel_type)
	if TEXT_TYPES[channel_type] then
		return "text"
	elseif VOICE_TYPES[channel_type] then
		return "voice"
	elseif DM_TYPES[channel_type] then
		return "dm"
	end
	return nil
end

local function make_entry(kind, id, name, detail, guild_id)
	return { kind = kind, id = id, name = name, detail = detail, guild_id = guild_id, search = name:lower() }
end

local function bit_set(value, bit)
	local number = tonumber(value)
	return number != nil and (number // bit) % 2 == 1
end

-- A channel is private when its overwrites hide it from @everyone, whose
-- role id is the server's id.
local function is_private(record, guild_id)
	local overwrites = record.permission_overwrites
	if type(overwrites) != "table" then
		overwrites = astral.discord.stored("channel_overwrites", $"{guild_id}:{record.id}")
	end
	if type(overwrites) != "table" then
		return false
	end
	for _, overwrite in ipairs(overwrites) do
		if type(overwrite) == "table" and overwrite.id == guild_id and bit_set(overwrite.deny, VIEW_CHANNEL) then
			return true
		end
	end
	return false
end

local function channel_icon(record, guild_id)
	local icons = CHANNEL_ICONS[record.type] or CHANNEL_ICONS[0]
	if is_private(record, guild_id) then
		return icons[2]
	end
	return record.nsfw == true and icons[3] or icons[1]
end

local function default_avatar(user_id)
	local id = math.tointeger(tonumber(user_id)) or 0
	return $"{CDN}/embed/avatars/{(id >> 22) % 6}.png"
end

local function user_avatar(user)
	if type(user) == "string" then
		user = astral.discord.user(user) or { id = user }
	end
	if type(user) != "table" or type(user.id) != "string" then
		return nil
	end
	if type(user.avatar) == "string" and user.avatar != "" then
		return $"{CDN}/avatars/{user.id}/{user.avatar}.png?size=64"
	end
	return default_avatar(user.id)
end

local function dm_image(channel)
	if type(channel.icon) == "string" and channel.icon != "" then
		return $"{CDN}/channel-icons/{channel.id}/{channel.icon}.png?size=64"
	end
	if channel.type == 3 then
		return nil
	end
	local recipient = (channel.recipients or {})[1] or (channel.recipient_ids or {})[1]
	return recipient and user_avatar(recipient)
end

local function guild_image(guild_id)
	local guild = astral.discord.guild(guild_id)
	local hash = type(guild) == "table" and guild.icon
	return type(hash) == "string" and hash != "" and $"{CDN}/icons/{guild_id}/{hash}.png?size=64" or nil
end

local function channel_entry(record, guild_id, guild_name)
	if type(record) != "table" or type(record.id) != "string" then
		return nil
	end
	local kind = kind_of(record.type)
	if kind == "dm" then
		local name = dm_name(record)
		if not name then
			return nil
		end
		local entry = make_entry("dm", record.id, name, nil, nil)
		entry.image = dm_image(record)
		entry.icon = entry.image == nil and "group" or nil
		return entry
	elseif kind and type(record.name) == "string" then
		local entry = make_entry(kind, record.id, record.name, guild_name, guild_id)
		entry.icon = channel_icon(record, guild_id)
		return entry
	end
	return nil
end

local function lookup(id)
	local known = index.by_id[id]
	if known then
		return known
	end
	local guild_id = astral.discord.channel_guild(id)
	if guild_id then
		local guild = astral.discord.guild(guild_id)
		local record = astral.discord.stored("channels", $"{guild_id}:{id}")
		return channel_entry(record, guild_id, type(guild) == "table" and guild.name or nil)
	end
	return channel_entry(astral.discord.stored("channels", $"0:{id}"), nil, nil)
end

-- Unread state ---------------------------------------------------------------

-- Snowflakes are decimal strings without leading zeros, so a longer one is
-- newer and equal lengths compare as text.
local function newer(a, b)
	return #a > #b or (#a == #b and a > b)
end

local function update_unread(channel_id)
	local listed = listed_unread[channel_id]
	if listed != nil then
		unread[channel_id] = listed and (last_message[channel_id] or "0") or nil
		return
	end
	local read, last = read_up_to[channel_id], last_message[channel_id]
	unread[channel_id] = (read and last and newer(last, read)) and last or nil
end

local function note_message(channel_id, message_id)
	if type(channel_id) != "string" or type(message_id) != "string" then
		return
	end
	local last = last_message[channel_id]
	if not last or newer(message_id, last) then
		last_message[channel_id] = message_id
		if listed_unread[channel_id] == false then
			listed_unread[channel_id] = nil
		end
		update_unread(channel_id)
	end
end

local function mark_read(channel_id, message_id)
	if type(channel_id) != "string" then
		return
	end
	local changed = mentions[channel_id] != nil or unread[channel_id] != nil
	mentions[channel_id] = nil
	listed_unread[channel_id] = nil
	read_up_to[channel_id] = message_id or last_message[channel_id] or read_up_to[channel_id] or "0"
	update_unread(channel_id)
	if changed then
		refresh_view()
	end
end

-- Discord labels a channel list row "unread, general (text channel)", and
-- names its mentions there too, so the server on screen is always right,
-- even when the plugin started after READY.
local function note_list_row(channel_id, label)
	local listed = label:find("^unread, ") != nil
	local count = tonumber(label:match("(%d+) mentions?"))
	local changed = listed_unread[channel_id] != listed
	listed_unread[channel_id] = listed
	update_unread(channel_id)
	if count and count > 0 and (not mentions[channel_id] or mentions[channel_id].count != count) then
		mentions[channel_id] = { count = count, at = mentions[channel_id] and mentions[channel_id].at or 0 }
		changed = true
	end
	if changed then
		refresh_view()
	end
end

local function note_channel(record)
	if type(record) == "table" and record.last_message_id then
		note_message(record.id, tostring(record.last_message_id))
	end
end

local function read_state_entries(read_state)
	if type(read_state) != "table" then
		return {}
	end
	return type(read_state.entries) == "table" and read_state.entries or read_state
end

local function track_ready(data)
	ready_generation += 1
	local generation = ready_generation
	local alive = || -> ready_generation == generation
	mentions, read_up_to, last_message, unread, listed_unread = {}, {}, {}, {}, {}
	in_chunks(read_state_entries(data.read_state), CHUNK, function(entry)
		if type(entry) != "table" or type(entry.id) != "string" then
			return
		end
		local count = tonumber(entry.mention_count) or 0
		if count > 0 then
			mentions[entry.id] = { count = count, at = 0 }
		end
		read_up_to[entry.id] = entry.last_message_id and tostring(entry.last_message_id) or "0"
		update_unread(entry.id)
	end, alive, function()
		in_chunks(data.private_channels or {}, CHUNK, note_channel, alive)
		in_chunks(data.guilds or {}, GUILDS_PER_TICK, function(guild)
			for _, channel in ipairs(type(guild) == "table" and guild.channels or {}) do
				note_channel(channel)
			end
		end, alive, refresh_view)
	end)
end

-- Index ----------------------------------------------------------------------

local function add_entry(target, entry)
	if not entry or target.by_id[entry.id] then
		return
	end
	target.entries[#target.entries + 1] = entry
	target.by_id[entry.id] = entry
	if entry.kind == "dm" then
		target.dms[#target.dms + 1] = entry.id
	elseif entry.kind != "guild" and entry.guild_id then
		local list = target.channels_of[entry.guild_id] or {}
		list[#list + 1] = entry.id
		target.channels_of[entry.guild_id] = list
	end
end

local function first_text_channel(rows)
	local categories = {}
	for _, row in ipairs(rows) do
		local value = row.value
		if type(value) == "table" and value.type == CATEGORY then
			categories[value.id] = value.position or 0
		end
	end
	local best, best_category, best_position = nil, nil, nil
	for _, row in ipairs(rows) do
		local value = row.value
		if type(value) == "table" and value.type == 0 then
			local category = value.parent_id and categories[value.parent_id] or -1
			local position = value.position or 0
			if
				not best
				or category < best_category
				or (category == best_category and position < best_position)
			then
				best, best_category, best_position = value.id, category, position
			end
		end
	end
	return best
end

local function index_rows(target, rows, guild)
	for _, row in ipairs(rows) do
		add_entry(target, channel_entry(row.value, guild and guild.id, guild and guild.name))
		note_channel(row.value)
	end
end

local function rebuild()
	build_generation += 1
	local generation = build_generation
	local fresh = new_index()
	index_rows(fresh, astral.discord.stored_scan("channels", DIRECT_MESSAGES, SCAN_LIMIT) or {}, nil)
	in_chunks(astral.discord.guilds() or {}, GUILDS_PER_TICK, function(guild)
		local rows = astral.discord.stored_scan("channels", guild.id, SCAN_LIMIT) or {}
		index_rows(fresh, rows, guild)
		fresh.first_channel[guild.id] = first_text_channel(rows)
		local entry = make_entry("guild", guild.id, guild.name, nil, guild.id)
		entry.image = guild_image(guild.id)
		entry.icon = entry.image == nil and "server" or nil
		add_entry(fresh, entry)
	end, || -> build_generation == generation, function()
		index = fresh
		indexed = true
		refresh_view()
	end)
end

-- Search ---------------------------------------------------------------------

local function fuzzy_pattern(needle)
	local parts = {}
	for character in needle:gmatch(utf8.charpattern) do
		parts[#parts + 1] = character:gsub("%W", "%%%0")
	end
	return table.concat(parts, ".-")
end

local function score(search, needle, pattern)
	local start = search:find(needle, 1, true)
	if start == 1 then
		return 3000 - #search
	elseif start then
		local before = search:sub(start - 1, start - 1)
		return (before:find("[%s%-_/.]") and 2000 or 1000) - #search
	elseif search:find(pattern) then
		return 500 - #search
	end
	return nil
end

-- `a` ranks above `b`.
local function better(a, b)
	return a.score > b.score or (a.score == b.score and a.entry.search < b.entry.search)
end

-- Keeps the best RESULT_LIMIT matches in a heap whose root is the worst kept
-- one, so a query that matches every channel never sorts them all.
local function keep_best(heap, found)
	local size = #heap
	if size < RESULT_LIMIT then
		heap[size + 1] = found
		local at = size + 1
		while at > 1 do
			local parent = at // 2
			if not better(heap[parent], heap[at]) then
				break
			end
			heap[parent], heap[at] = heap[at], heap[parent]
			at = parent
		end
		return
	end
	if not better(found, heap[1]) then
		return
	end
	heap[1] = found
	local at = 1
	while true do
		local left, right, worst = at * 2, at * 2 + 1, at
		if left <= size and better(heap[worst], heap[left]) then
			worst = left
		end
		if right <= size and better(heap[worst], heap[right]) then
			worst = right
		end
		if worst == at then
			break
		end
		heap[worst], heap[at] = heap[at], heap[worst]
		at = worst
	end
end

local function parse_query(query)
	query = query:match("^%s*(.-)%s*$"):lower()
	local kind = PREFIXES[query:sub(1, 1)]
	if kind then
		query = query:sub(2):match("^%s*(.-)$")
	end
	return query, kind
end

local function search(query, done)
	local needle, kind = parse_query(query)
	-- One letter only names a DM or a server; channels need two.
	local short = kind == nil and utf8.len(needle) == 1
	local pattern = fuzzy_pattern(needle)
	local searched = index
	local found = {}
	in_chunks(searched.entries, CHUNK, function(entry)
		local wanted = kind and entry.kind == kind or not kind and (not short or entry.kind == "dm" or entry.kind == "guild")
		if wanted then
			local value = needle == "" and 0 or score(entry.search, needle, pattern)
			if value then
				local boost = (mentions[entry.id] and 100 or 0)
					+ (unread[entry.id] and 50 or 0)
					+ ((kind == nil and not short) and KIND_BONUS[entry.kind] or 0)
				keep_best(found, { entry = entry, score = value + boost })
			end
		end
	end, function()
		if index == searched then
			return true
		end
		search(query, done)
		return false
	end, function()
		table.sort(found, better)
		local results = {}
		for at, kept in ipairs(found) do
			results[at] = kept.entry
		end
		done(results)
	end)
end

-- Default sections -------------------------------------------------------------

local function remember(channel_id)
	if type(channel_id) != "string" or recent[1] == channel_id then
		return
	end
	local kept = { channel_id }
	for _, id in ipairs(recent) do
		if id != channel_id and #kept < RECENT_KEPT then
			kept[#kept + 1] = id
		end
	end
	recent = kept
	astral.storage.set(RECENT_KEY, recent)
end

-- Up to `limit` entries for `ids`, skipping and then adding to `listed`, so
-- a channel shows in one section only.
local function entries_for(ids, limit, listed)
	local entries = {}
	for _, id in ipairs(ids) do
		local entry = not listed[id] and lookup(id)
		if entry then
			listed[id] = true
			entries[#entries + 1] = entry
			if #entries == limit then
				break
			end
		end
	end
	return entries
end

local function mention_count(id)
	local mention = mentions[id]
	if mention then
		return mention.count
	end
	local entry = unread[id] and index.by_id[id]
	return entry and entry.kind == "dm" and 1 or nil
end

-- Mentions, and every unread DM, which Discord counts as a mention too.
local function mention_ids()
	local ids, seen = {}, {}
	for id in pairs(mentions) do
		ids[#ids + 1], seen[id] = id, true
	end
	for _, id in ipairs(index.dms) do
		if not seen[id] and unread[id] then
			ids[#ids + 1] = id
		end
	end
	local keyed = {}
	for at, id in ipairs(ids) do
		keyed[at] = { id = id, at = mentions[id] and mentions[id].at or 0, last = last_message[id] or "0" }
	end
	table.sort(keyed, function(a, b)
		if a.at != b.at then
			return a.at > b.at
		elseif a.last != b.last then
			return newer(a.last, b.last)
		end
		return a.id > b.id
	end)
	for at, entry in ipairs(keyed) do
		ids[at] = entry.id
	end
	return ids
end

-- Unread channels of the server the user is in, newest first.
local function unread_ids(guild_id)
	local ids = {}
	if not guild_id then
		return ids
	end
	for _, id in ipairs(index.channels_of[guild_id] or {}) do
		if unread[id] and not astral.discord.muted(id) then
			ids[#ids + 1] = id
		end
	end
	table.sort(ids, |a, b| -> newer(unread[a], unread[b]))
	return ids
end

-- Sheet ----------------------------------------------------------------------

local function result_row(entry, action)
	local count = mention_count(entry.id)
	local bright = count != nil or unread[entry.id] != nil
	return {
		type = astral.SheetItemType.Row,
		background = ROW_BACKGROUND,
		radius = 8,
		padding = 10,
		spacing = 10,
		action = action,
		items = {
			entry.image and {
				type = astral.SheetItemType.Image,
				url = entry.image,
				size = ICON_SIZE,
				round = entry.kind == "dm",
				radius = 6,
				fit = "cover",
			} or {
				type = astral.SheetItemType.Icon,
				name = entry.icon or "text",
				size = ICON_SIZE - 4,
				color = bright and astral.SheetColor.Primary or astral.SheetColor.Muted,
			},
			{
				type = astral.SheetItemType.Text,
				text = entry.name,
				color = bright and astral.SheetColor.Primary or astral.SheetColor.Muted,
				bold = bright,
				grow = true,
				lines = 1,
			},
			entry.detail and {
				type = astral.SheetItemType.Text,
				text = entry.detail,
				color = astral.SheetColor.Muted,
				size = 12,
				lines = 1,
			} or false,
			count and {
				type = astral.SheetItemType.Text,
				text = count > 99 and "99+" or tostring(count),
				color = BADGE_TEXT,
				background = BADGE_BACKGROUND,
				radius = 9,
				padding = 4,
				size = 12,
				bold = true,
			} or false,
		},
	}
end

local function compact(items)
	local kept = {}
	for _, item in ipairs(items) do
		if item then
			kept[#kept + 1] = item
		end
	end
	return kept
end

local function section_title(text)
	return { type = astral.SheetItemType.Text, text = text, bold = true, size = 12, color = astral.SheetColor.Muted }
end

local function note(text)
	return { type = astral.SheetItemType.Text, text = text, size = 13, color = astral.SheetColor.Muted }
end

local function open_entry(entry)
	if entry.kind == "guild" then
		local channel = index.first_channel[entry.id]
		if channel then
			astral.ui.open_channel(channel)
		else
			astral.ui.open($"discord://-/channels/{entry.id}")
		end
	else
		astral.ui.open_channel(entry.id)
	end
end

local function open_switcher(channel_id)
	if open_view then
		open_view.close()
	end
	local current = channel_id or recent[1]
	local guild_id = current and astral.discord.channel_guild(current)
	local view = {}
	local query = ""
	local results = nil
	local shown = {}
	local sheet

	local function render()
		shown = {}
		local items = {}
		local function add_rows(entries)
			local rows = {}
			for _, entry in ipairs(entries) do
				shown[#shown + 1] = entry
				rows[#rows + 1] = result_row(entry, $"open:{#shown}")
			end
			if #rows > 0 then
				items[#items + 1] = { type = astral.SheetItemType.Column, spacing = ROW_SPACING, items = rows }
			end
		end
		local function add_section(title, entries)
			if #entries > 0 then
				items[#items + 1] = section_title(title)
				add_rows(entries)
			end
		end
		if query:match("^%s*$") then
			local listed = current and { [current] = true } or {}
			add_section(t("RECENT"), entries_for(recent, RECENT_SHOWN, listed))
			add_section(t("MENTIONS"), entries_for(mention_ids(), SECTION_SHOWN, listed))
			add_section(t("UNREAD"), entries_for(unread_ids(guild_id), SECTION_SHOWN, listed))
			if #shown == 0 then
				items[#items + 1] = note(t("EMPTY"))
			end
			items[#items + 1] = note(t("TIP"))
		elseif results then
			if #results == 0 then
				items[#items + 1] = note(indexed and t("NO_RESULTS") or t("INDEXING"))
			end
			add_rows(results)
		end
		return {
			title = t("TITLE"),
			expanded = true,
			header = {
				{
					type = astral.SheetItemType.Input,
					key = "query",
					value = query,
					placeholder = t("PLACEHOLDER"),
					change_action = "query",
				},
			},
			items = compact(items),
		}
	end

	local function run_search()
		local asked = query
		if asked:match("^%s*$") then
			results = nil
			sheet:update(render())
			return
		end
		search(asked, function(found)
			if open_view == view and query == asked then
				results = found
				sheet:update(render())
			end
		end)
	end

	sheet = astral.ui.sheet(render(), function(action, value)
		if action == "closed" then
			if open_view == view then
				open_view = nil
			end
		elseif action == "query" then
			query = value or ""
			run_search()
		else
			local position = tonumber(action:match("^open:(%d+)$"))
			local entry = position and shown[position]
			if entry then
				sheet:close()
				open_entry(entry)
			end
		end
	end)
	view.refresh = run_search
	view.close = function()
		if open_view == view then
			open_view = nil
		end
		sheet:close()
	end
	open_view = view
end

-- Wiring ---------------------------------------------------------------------

astral.ui.insert({ id = BELL, path = "^" }, function()
	return {
		type = astral.InsertNodeType.View,
		position = astral.InsertPosition.Start,
		row = true,
		justify = astral.Justify.Center,
		align = astral.Align.Center,
		width = 36,
		height = 36,
		action = "open",
		label = t("BUTTON"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_magnifying_glass",
				width = 20,
				height = 20,
				color = "text",
			},
		},
	}
end, function(node)
	open_switcher(node and node.channel_id)
end)

astral.ui.patch({ id = "navigation.channel:" }, function(node)
	local label = node.label
	if label == nil and node.node then
		local found = astral.ui.node(node.node)
		label = found and found.label
	end
	if type(label) == "string" and type(node.key) == "string" and node.key != "" then
		note_list_row(node.key, label)
	end
	return nil
end)

astral.ui.patch("message-row", function(node)
	local channel_id = node.channel_id
	if channel_id then
		remember(channel_id)
		note_message(channel_id, node.message_id)
		if mentions[channel_id] or unread[channel_id] then
			mark_read(channel_id)
		end
	end
	return nil
end)

astral.events.on(astral.Event.MessageCreate, function(message)
	local channel_id = message.channel_id
	if read_up_to[channel_id] == nil then
		read_up_to[channel_id] = "0"
	end
	note_message(channel_id, message.message_id)
	if message.from_me or message.open then
		mark_read(channel_id, message.message_id)
		return
	end
	if message.mentioned or message.everyone or message.role_mentioned or message.direct then
		local entry = mentions[channel_id] or { count = 0, at = 0 }
		entry.count += 1
		entry.at = astral.time.now_ms()
		mentions[channel_id] = entry
	end
	refresh_view()
end)

local reindex_timer = nil

astral.events.on(astral.Event.Gateway, function(event)
	local data = event.data or {}
	if event.type == "READY" then
		track_ready(data)
		rebuild()
	elseif event.type == "MESSAGE_ACK" then
		mark_read(data.channel_id, data.message_id)
	elseif REINDEX[event.type] then
		if reindex_timer then
			astral.time.cancel(reindex_timer)
		end
		reindex_timer = astral.time.after(2000, function()
			reindex_timer = nil
			rebuild()
		end)
	end
	return nil
end, { "READY", "MESSAGE_ACK", "CHANNEL_CREATE", "CHANNEL_UPDATE", "CHANNEL_DELETE", "GUILD_CREATE", "GUILD_UPDATE", "GUILD_DELETE" })

rebuild()
