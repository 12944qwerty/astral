local insert_selector, insert_build, insert_action, patcher, list_patcher, on_message, on_gateway
local sheet_spec, sheet_handler
local stored_values = {}
local opened, opened_urls, timers = {}, {}, {}
local closed = 0
local guild_of = {}
local now = 1000

local guilds = {
	{ id = "100", name = "Pluto Lounge", icon = "pluto" },
	{ id = "200", name = "Rust Crew" },
}
local channels = {
	["00000000000000000000:"] = {
		{ key = "0:900", value = { id = "900", type = 1, recipient_ids = { "50" } } },
		{ key = "0:901", value = { id = "901", type = 3, name = "weekend plans" } },
		{ key = "0:902", value = { id = "902", type = 1, recipient_ids = { "51" } } },
	},
	["100"] = {
		{ key = "100:10", value = { id = "10", type = 4, name = "Info", position = 0 } },
		{ key = "100:11", value = { id = "11", type = 0, name = "general", position = 2, parent_id = "10", last_message_id = "1100" } },
		{
			key = "100:12",
			value = {
				id = "12",
				type = 0,
				name = "rules",
				position = 1,
				parent_id = "10",
				permission_overwrites = { { id = "100", type = 0, allow = "0", deny = "1024" } },
			},
		},
		{ key = "100:13", value = { id = "13", type = 2, name = "hangout", position = 3 } },
	},
	["200"] = {
		{ key = "200:21", value = { id = "21", type = 0, name = "general-help", position = 0, last_message_id = "2100" } },
		{ key = "200:22", value = { id = "22", type = 5, name = "announcements", position = 1, last_message_id = "2200" } },
		{ key = "200:24", value = { id = "24", type = 0, name = "memes", position = 2, last_message_id = "2400", nsfw = true } },
		{ key = "200:25", value = { id = "25", type = 0, name = "muted-spam", position = 3, last_message_id = "2500" } },
	},
}

astral = {
	i18n = { t = |key| -> key },
	SheetItemType = { Row = "row", Text = "text", Input = "input", Column = "column", Image = "image", Icon = "icon" },
	SheetColor = { Muted = "muted", Primary = "primary" },
	InsertNodeType = { View = "view", Image = "image" },
	InsertPosition = { Start = "start" },
	Justify = { Center = "center" },
	Align = { Center = "center" },
	Event = { Gateway = "gateway", MessageCreate = "message.create" },
	storage = {
		get = function(key, fallback)
			return stored_values[key] ?? fallback
		end,
		set = function(key, value)
			stored_values[key] = value
		end,
	},
	time = {
		now_ms = || -> now,
		after = function(_, fn)
			timers[#timers + 1] = fn
			return #timers
		end,
		cancel = function(timer)
			timers[timer] = false
		end,
	},
	discord = {
		guilds = || -> guilds,
		guild = function(id)
			for _, guild in ipairs(guilds) do
				if guild.id == id then
					return guild
				end
			end
			return nil
		end,
		channel_guild = function(id)
			if guild_of[id] == nil then
				for guild_id, rows in pairs(channels) do
					for _row_index, row in ipairs(rows) do
						if guild_id != "00000000000000000000:" then
							guild_of[row.value.id] = guild_id
						end
					end
				end
				guild_of[id] = guild_of[id] or false
			end
			return guild_of[id] or nil
		end,
		stored = function(_, key)
			local guild_id, id = key:match("^(%d+):(%d+)$")
			for _row_index, row in ipairs(channels[guild_id == "0" and "00000000000000000000:" or guild_id] or {}) do
				if row.value.id == id then
					return row.value
				end
			end
			return nil
		end,
		stored_scan = |_, prefix| -> channels[prefix] or {},
		user = function(id)
			if id == "50" then
				return { id = "50", username = "kfish", global_name = "Krish" }
			end
			return id == "51" and { id = "51", username = "ada", avatar = "a1b2" } or nil
		end,
		muted = |id| -> id == "25",
	},
	events = {
		on = function(event, fn)
			if event == "message.create" then
				on_message = fn
			else
				on_gateway = fn
			end
		end,
	},
	ui = {
		insert = function(selector, build, action)
			insert_selector, insert_build, insert_action = selector, build, action
		end,
		patch = function(selector, fn)
			if type(selector) == "table" and selector.id == "navigation.channel:" then
				list_patcher = fn
			else
				patcher = fn
			end
		end,
		node = |id| -> id == 77 and { label = "unread, general (text channel)" } or nil,
		sheet = function(spec, fn)
			sheet_spec, sheet_handler = spec, fn
			return {
				update = function(_, next_spec)
					sheet_spec = next_spec
				end,
				close = function()
					closed += 1
					sheet_handler("closed", "")
				end,
			}
		end,
		open_channel = function(id)
			opened[#opened + 1] = id
		end,
		open = function(url)
			opened_urls[#opened_urls + 1] = url
		end,
	},
}
dofile(arg[1])

-- astral stops a plugin whose call runs past 200,000 instructions; count
-- each call the same way, a thousand instructions at a time.
local BUDGET = 200000
local heaviest = 0
local function measured(fn, ...)
	local spent = 0
	debug.sethook(function()
		spent += 1000
	end, "", 1000)
	local results = table.pack(fn(...))
	debug.sethook()
	heaviest = math.max(heaviest, spent)
	return table.unpack(results, 1, results.n)
end

local function drain()
	while #timers > 0 do
		local pending = timers
		timers = {}
		for _, fn in ipairs(pending) do
			if fn then
				measured(fn)
			end
		end
	end
end

local function rows()
	local found = {}
	for _, item in ipairs(sheet_spec.items) do
		for _row_index, row in ipairs(item.type == "column" and item.items or {}) do
			found[#found + 1] = row
		end
	end
	return found
end

local function row_name(row)
	return row.items[2].text
end

local function badge(row)
	return row.items[#row.items].background and row.items[#row.items].text or nil
end

local function type_query(text)
	sheet_handler("query", text)
	drain()
end

drain()

-- The button sits before the bell.
assert(insert_selector.id == "you_bar_notifications_button" and insert_selector.path == "^", "targets the bell's row")
local button = insert_build({})
assert(button.position == "start" and button.action == "open", "the button goes first and opens the switcher")
assert(button.children[1].icon == "res://ic_mana_magnifying_glass", "the button shows a magnifying glass")
assert(button.children[1].width == 20, "the icon matches the bell's size")

-- Recent channels come from the chats the user opens.
for _, id in ipairs({ "11", "11", "21", "13", "900" }) do
	patcher({ channel_id = id })
end
assert(stored_values.recent[1] == "900" and stored_values.recent[4] == "11", "remembers channels, newest first")
assert(#stored_values.recent == 4, "a channel opened twice in a row is stored once")

-- Mentions and unread channels come from READY, new messages and acks.
on_gateway({
	type = "READY",
	data = {
		read_state = {
			entries = {
				{ id = "22", mention_count = 3, last_message_id = "2000" },
				{ id = "11", mention_count = 0, last_message_id = "1100" },
				{ id = "21", mention_count = 0, last_message_id = "2050" },
				{ id = "24", mention_count = 0, last_message_id = "2400" },
				{ id = "25", mention_count = 0, last_message_id = "2000" },
				{ id = "902", mention_count = 0, last_message_id = "10" },
			},
		},
		private_channels = { { id = "902", type = 1, last_message_id = "20" } },
		guilds = { { id = "200", channels = { { id = "24", last_message_id = "2450" } } } },
	},
})
drain()
now = 2000
on_message({ channel_id = "901", message_id = "3000", direct = true })
on_message({ channel_id = "12", message_id = "3001" })
on_message({ channel_id = "11", message_id = "3002", mentioned = true, open = true })
on_message({ channel_id = "13", message_id = "3003", from_me = true })
on_message({ channel_id = "21", message_id = "3004", mentioned = true })

insert_action({ channel_id = "25" }, "open")
drain()

local function sections()
	local found, current = {}, nil
	for _, item in ipairs(sheet_spec.items) do
		if item.type == "text" and item.size == 12 then
			current = { title = item.text, rows = {} }
			found[#found + 1] = current
		elseif item.type == "column" then
			for _row_index, row in ipairs(item.items) do
				current.rows[#current.rows + 1] = row
			end
		end
	end
	return found
end

local default = sections()
assert(#default == 3, "shows previous channels, mentions and unread channels")
assert(default[1].title == "RECENT" and #default[1].rows == 3, "three previous channels")
assert(row_name(default[1].rows[1]) == "Krish", "a DM is named after its recipient")
assert(row_name(default[1].rows[2]) == "hangout" and row_name(default[1].rows[3]) == "general-help", "previous channels in order")
assert(row_name(default[2].rows[1]) == "weekend plans" and badge(default[2].rows[1]) == "1", "the newest mention first")
assert(row_name(default[2].rows[2]) == "announcements" and badge(default[2].rows[2]) == "3", "READY mentions keep their count")
assert(row_name(default[2].rows[3]) == "ada" and badge(default[2].rows[3]) == "1", "an unread DM counts as a mention")
assert(#default[2].rows == 3, "a previous channel isn't listed again under mentions")
assert(default[3].rows[1].items[3].text == "Rust Crew", "unread channels come from the server the user is in")
local unread_names = {}
for _, row in ipairs(default[3].rows) do
	unread_names[#unread_names + 1] = row_name(row)
end
assert(table.concat(unread_names, ",") == "memes", "only the current server's unread channels, without muted ones")
assert(default[3].rows[1].items[2].bold and default[3].rows[1].items[2].color == "primary", "unread channels are highlighted")
assert(not default[1].rows[2].items[2].bold and default[1].rows[2].items[2].color == "muted", "read channels are muted")
assert(default[1].rows[1].background == "#1F97979F", "each row has a faint highlight")

local input = sheet_spec.header[1]
assert(input.type == "input" and input.change_action == "query", "a search box sits on top")
assert(input.action == nil, "the search box has no send button")

on_gateway({ type = "MESSAGE_ACK", data = { channel_id = "22", message_id = "2200" } })
drain()
assert(#sections()[2].rows == 2, "an ack clears the mention")
patcher({ channel_id = "24", message_id = "2450" })
drain()
local function unread_section()
	for _, section in ipairs(sections()) do
		if section.title == "UNREAD" then
			return section
		end
	end
	return nil
end
assert(unread_section() == nil, "opening the only unread channel clears the section")
patcher({ channel_id = "901", message_id = "3000" })
drain()
local mentioned = sections()[2]
assert(row_name(sections()[1].rows[1]) == "weekend plans", "the opened channel becomes the newest previous channel")
assert(#mentioned.rows == 2 and row_name(mentioned.rows[2]) == "ada", "opening a mentioned channel clears the mention")
assert(row_name(mentioned.rows[1]) == "general-help", "a channel that drops out of previous channels shows its mention")

sheet_handler("closed", "")
insert_action({ channel_id = "11" }, "open")
drain()
assert(#unread_section().rows == 1 and row_name(unread_section().rows[1]) == "rules", "another server lists its own unread channels")
sheet_handler("closed", "")
insert_action({ channel_id = "900" }, "open")
drain()
assert(unread_section() == nil, "a DM has no server, so no unread channels")
for _, row in ipairs(sections()[1].rows) do
	assert(row_name(row) != "Krish", "the channel the user is in isn't listed")
end
assert(row_name(sections()[1].rows[1]) == "weekend plans", "previous channels start after the current one")

-- Discord's channel list labels say which channels are unread.
sheet_handler("closed", "")
list_patcher({ key = "13", label = "unread, hangout (voice channel)" })
list_patcher({ key = "11", node = 77 })
list_patcher({ key = "12", label = "rules (text channel)" })
insert_action({ channel_id = "21" }, "open")
drain()
assert(#sections() >= 1, "the sheet opens")
sheet_handler("closed", "")
insert_action({ channel_id = "12" }, "open")
drain()
local listed_names = {}
for _, row in ipairs(unread_section().rows) do
	listed_names[#listed_names + 1] = row_name(row)
end
table.sort(listed_names)
assert(table.concat(listed_names, ",") == "general,hangout", "list labels mark channels unread or read")
list_patcher({ key = "11", label = "general (text channel)" })
drain()
assert(#unread_section().rows == 1, "a row drawn as read clears it")
list_patcher({ key = "13", label = "hangout (voice channel)" })
drain()
assert(unread_section() == nil, "every channel read")
list_patcher({ key = "12", label = "unread, rules (text channel)" })
sheet_handler("closed", "")
sheet_handler("closed", "")
patcher({ channel_id = "13" })
insert_action({}, "open")
drain()
assert(row_name(unread_section().rows[1]) == "rules", "without the open channel, the last one visited picks the server")
for _, row in ipairs(sections()[1].rows) do
	assert(row_name(row) != "hangout", "the last channel visited counts as the current one")
end

-- Icons match Discord's own.
type_query("#")
local icons = {}
for _, row in ipairs(rows()) do
	icons[row_name(row)] = row.items[1].name
end
assert(icons.general == "text" and icons.announcements == "announcements", "text and announcement channels")
assert(icons.rules == "text_lock", "a channel hidden from @everyone is private")
assert(icons.memes == "text_warning", "an age-restricted channel")
type_query("!")
assert(rows()[1].items[1].name == "voice_normal", "a voice channel")
type_query("@")
local images = {}
for _, row in ipairs(rows()) do
	images[row_name(row)] = row.items[1]
end
assert(images.Krish.url == "https://cdn.discordapp.com/embed/avatars/0.png" and images.Krish.round, "a DM without an avatar")
assert(images.ada.url == "https://cdn.discordapp.com/avatars/51/a1b2.png?size=64", "a DM shows its user's avatar")
assert(images["weekend plans"].name == "group", "a group DM without an icon")
type_query("*")
for _, row in ipairs(rows()) do
	images[row_name(row)] = row.items[1]
end
assert(images["Pluto Lounge"].url == "https://cdn.discordapp.com/icons/100/pluto.png?size=64", "a server shows its icon")
assert(images["Rust Crew"].name == "server", "a server without an icon")

-- One letter names DMs and servers; two letters rank DMs, channels, then servers.
type_query("k")
local short = {}
for _, row in ipairs(rows()) do
	short[#short + 1] = row_name(row)
end
table.sort(short)
assert(table.concat(short, ",") == "Krish,weekend plans", "one letter finds only DMs and servers")
type_query("ru")
assert(row_name(rows()[1]) == "rules" and row_name(rows()[2]) == "Rust Crew", "a channel prefix beats a server prefix")
type_query("p")
assert(row_name(rows()[1]) == "Pluto Lounge", "one letter finds servers")
type_query("pl")
assert(row_name(rows()[1]) == "weekend plans", "DMs come before servers")

-- Searching updates as the user types.
type_query("gen")
local found = rows()
assert(row_name(found[1]) == "general-help" and row_name(found[2]) == "general", "unread prefix matches come first")
assert(found[2].items[3].text == "Pluto Lounge", "a channel names its server")

type_query("gnrl")
assert(row_name(rows()[1]) == "general-help", "fuzzy matches find letters in order")

type_query("!")
assert(#rows() == 1 and row_name(rows()[1]) == "hangout", "! lists voice channels")

type_query("@kr")
assert(#rows() == 1 and row_name(rows()[1]) == "Krish", "@ searches DMs")

type_query("* rust")
assert(#rows() == 1 and row_name(rows()[1]) == "Rust Crew", "* searches servers")

type_query("zzz")
assert(#rows() == 0 and sheet_spec.items[1].text == "NO_RESULTS", "says when nothing matches")

-- Opening results.
type_query("* pluto")
sheet_handler("open:1", "")
assert(opened[#opened] == "12" and closed == 1, "a server opens its first text channel and closes the sheet")

insert_action({}, "open")
type_query("#announce")
sheet_handler("open:1", "")
assert(opened[#opened] == "22", "tapping a result opens that channel")

-- Channel changes rebuild the index.
insert_action({}, "open")
channels["200"][#channels["200"] + 1] = { key = "200:23", value = { id = "23", type = 0, name = "showcase" } }
on_gateway({ type = "CHANNEL_CREATE", data = { id = "23" } })
on_gateway({ type = "CHANNEL_UPDATE", data = { id = "23" } })
drain()
type_query("showcase")
assert(#rows() == 1, "new channels are searchable")

-- A large account: a short search matches thousands of channels.
sheet_handler("closed", "")
local read_states = {}
for guild = 1, 100 do
	local guild_id = tostring(9000000 + guild)
	guilds[#guilds + 1] = { id = guild_id, name = $"server {guild}" }
	local rows_of_guild = {}
	for channel = 1, 200 do
		local id = tostring(guild * 1000 + channel)
		rows_of_guild[channel] = {
			key = $"{guild_id}:{id}",
			value = { id = id, type = 0, name = $"channel {channel}", position = channel, last_message_id = "9" },
		}
		guild_of[id] = guild_id
		read_states[#read_states + 1] = { id = id, mention_count = channel == 1 and 1 or 0, last_message_id = "1" }
	end
	channels[guild_id] = rows_of_guild
end
for guild_id, rows_of_guild in pairs(channels) do
	for _row_index, row in ipairs(rows_of_guild) do
		guild_of[row.value.id] = guild_id != "00000000000000000000:" and guild_id or false
	end
end
astral.discord.channel_guild = |id| -> guild_of[id] or nil
local records = {}
for _guild_id, rows_of_guild in pairs(channels) do
	for _row_index, row in ipairs(rows_of_guild) do
		records[row.key] = row.value
	end
end
astral.discord.stored = |table_name, key| -> table_name == "channels" and records[key] or nil
heaviest = 0
measured(on_gateway, { type = "READY", data = { read_state = { entries = read_states } } })
drain()
measured(insert_action, { channel_id = "101001" }, "open")
drain()
measured(sheet_handler, "query", "ch")
drain()
assert(#rows() == 30, "a search matching every channel shows the best thirty")
measured(sheet_handler, "query", "s")
drain()
assert(#rows() == 30, "one letter searches the hundred servers")
assert(heaviest < BUDGET // 2, $"every call stays well inside astral's budget (heaviest {heaviest})")

print("quick-switcher ok")
