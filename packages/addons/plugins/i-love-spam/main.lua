local SPAMMER = 1048576

local function without_spammer(flags)
	local value = tonumber(flags)
	if not value or math.floor(value / SPAMMER) % 2 == 0 then
		return flags, false
	end
	return value - SPAMMER, true
end

local function clear_user(user)
	if type(user) != "table" then
		return false
	end
	local changed = false
	for _, key in ipairs({ "public_flags", "flags" }) do
		local flags, cleared = without_spammer(user[key])
		if cleared then
			user[key] = flags
			changed = true
		end
	end
	return changed
end

local function clear_message(message)
	if type(message) != "table" then
		return false
	end
	local changed = clear_user(message.author)
	for _, user in ipairs(message.mentions or {}) do
		changed = clear_user(user) or changed
	end
	if type(message.referenced_message) == "table" then
		changed = clear_message(message.referenced_message) or changed
	end
	return changed
end

local function clear_users(users)
	local changed = false
	for _, user in ipairs(type(users) == "table" and users or {}) do
		changed = clear_user(user) or changed
	end
	return changed
end

astral.events.on(astral.Event.Gateway, function(event)
	local data = event.data
	if type(data) != "table" then
		return nil
	end
	if event.type == "MESSAGE_CREATE" or event.type == "MESSAGE_UPDATE" then
		return clear_message(data) and data or nil
	end
	if event.type == "READY" or event.type == "READY_SUPPLEMENTAL" then
		return clear_users(data.users) and data or nil
	end
	return nil
end, { "MESSAGE_CREATE", "MESSAGE_UPDATE", "READY", "READY_SUPPLEMENTAL" })

local function clear_history(_request, response)
	local messages = response.status == 200 and astral.json.decode(response.body)
	if type(messages) != "table" then
		return nil
	end
	local changed = false
	for _, message in ipairs(messages) do
		changed = clear_message(message) or changed
	end
	return changed and { body = astral.json.encode(messages) } or nil
end

astral.net.intercept({ method = "GET", path = "^/api/v%d+/channels/%d+/messages$", response = clear_history })
