local SCAN_LIMIT = 200
local INCOMING_REQUEST = 3
local DIRECT_MESSAGES = "00000000000000000000:"
local BELL = "you_bar_notifications_button"
local TRACKED_EVENTS = { "READY", "RELATIONSHIP_ADD", "RELATIONSHIP_UPDATE", "RELATIONSHIP_REMOVE", "CHANNEL_CREATE", "CHANNEL_UPDATE", "CHANNEL_DELETE" }
local t = astral.i18n.t
local settings = astral.settings.values

astral.settings.switch("friendRequests", t("FRIEND_REQUESTS"), true, { subtitle = t("FRIEND_REQUESTS_SUBTITLE") })
astral.settings.switch("messageRequests", t("MESSAGE_REQUESTS"), true, { subtitle = t("MESSAGE_REQUESTS_SUBTITLE") })

local friend_requests = {}
local message_requests = {}

local function is_message_request(channel)
	return channel.is_message_request == true or channel.is_spam == true
end

local function track_relationship(relationship)
	friend_requests[relationship.id] = relationship.type == INCOMING_REQUEST or nil
end

local function track_channel(channel)
	message_requests[channel.id] = is_message_request(channel) or nil
end

local function size(set)
	local found = 0
	for _ in pairs(set) do
		found += 1
	end
	return found
end

local function seed_from_store()
	for _, row in ipairs(astral.discord.stored_scan("relationships", "", SCAN_LIMIT)) do
		track_relationship(row.value)
	end
	for _, row in ipairs(astral.discord.stored_scan("channels", DIRECT_MESSAGES, SCAN_LIMIT)) do
		track_channel(row.value)
	end
end

local function track_ready(data)
	friend_requests = {}
	message_requests = {}
	for _, relationship in ipairs(data.relationships or {}) do
		track_relationship(relationship)
	end
	for _, channel in ipairs(data.private_channels or {}) do
		track_channel(channel)
	end
end

local function track(event)
	local data = event.data or {}
	if event.type == "READY" then
		track_ready(data)
	elseif event.type == "RELATIONSHIP_REMOVE" then
		friend_requests[data.id] = nil
	elseif event.type:find("^RELATIONSHIP_") then
		track_relationship(data)
	elseif event.type == "CHANNEL_DELETE" then
		message_requests[data.id] = nil
	else
		track_channel(data)
	end
end

local function hidden_count()
	return (settings.friendRequests and size(friend_requests) or 0) + (settings.messageRequests and size(message_requests) or 0)
end

local function badge_count(label)
	return tonumber(tostring(label or ""):match("^(%d+)"))
end

local function shown_count(label)
	local total = badge_count(label)
	return total and total - hidden_count()
end

local function label_of(id)
	local node = id and astral.ui.node(id)
	return node and node.label
end

astral.ui.patch({ within = BELL, type = astral.PatchNodeType.Text }, function(node)
	local label = label_of(node.node)
	local shown = shown_count(label)
	if not shown or shown == badge_count(label) then
		return nil
	end
	return shown > 0 and { label = { text = tostring(shown) } } or { hidden = true }
end)

astral.settings.on_change("friendRequests", astral.ui.refresh)
astral.settings.on_change("messageRequests", astral.ui.refresh)

astral.events.on(astral.Event.Gateway, function(event)
	track(event)
	astral.ui.refresh()
	return nil
end, TRACKED_EVENTS)

seed_from_store()
astral.ui.refresh()
