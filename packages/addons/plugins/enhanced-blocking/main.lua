local DEFAULT_PAGE = 50
local WIDE_PAGE = 100

local settings = astral.settings.section("Enhanced Blocking")

settings:text(
	"users",
	"Hidden user IDs",
	"",
	{ max_length = 8192, subtitle = "One Discord user ID per line, up to 400 users." }
)
settings:text("keywords", "Hidden keywords", "", {
	max_length = 8192,
	subtitle = "Hide messages containing any of the first 64 words or phrases, up to 128 bytes each.",
})
settings:switch("replies", "Hide replies", true, "Also hide replies to listed users")
settings:switch("blocked", "Users you blocked", true, "Hide messages from people you blocked in Discord")

local cached_users
local cached_keywords
local hidden_users = {}
local keywords = {}

local function lines(value, maximum_count, maximum_length)
	local result = {}
	for raw in ($"{value}\n"):gmatch("(.-)\n") do
		local line = raw:gsub("\r", ""):match("^%s*(.-)%s*$")
		if line != "" and #line <= maximum_length then
			result[#result + 1] = line
			if #result >= maximum_count then
				break
			end
		end
	end
	return result
end

local function refresh_rules()
	local users = astral.settings.values.users or ""
	local words = astral.settings.values.keywords or ""
	if users != cached_users then
		cached_users = users
		hidden_users = {}
		for _, id in ipairs(lines(users, 400, 20)) do
			if #id >= 15 and #id <= 20 and id:match("^%d+$") then
				hidden_users[id] = true
			end
		end
	end
	if words != cached_keywords then
		cached_keywords = words
		keywords = lines(words, 64, 128)
	end
end

local function hidden_user(id)
	if type(id) != "string" then
		return false
	end
	return hidden_users[id] == true or (astral.settings.values.blocked and astral.discord.relationship(id) == "blocked")
end

local function hides_content(content)
	local normalized = content:lower()
	for _, keyword in ipairs(keywords) do
		if normalized:find(keyword:lower(), 1, true) then
			return true
		end
	end
	return false
end

local function referenced_author(message)
	local reference = message and message.reference
	if type(reference) != "table" or not reference.channel_id or not reference.message_id then
		return nil
	end
	local referenced = astral.discord.message(reference.channel_id, reference.message_id)
	return referenced and referenced.author and referenced.author.id
end

local function hides_loaded(node)
	if not node.message_id or not node.channel_id then
		return false
	end
	refresh_rules()
	local message = astral.discord.message(node.channel_id, node.message_id)
	local author = node.author_id or (message and message.author and message.author.id)
	if hidden_user(author) or (message and message.content and hides_content(message.content)) then
		return true
	end
	return astral.settings.values.replies and hidden_user(referenced_author(message)) or false
end

astral.ui.patch("message-row", function(node)
	if hides_loaded(node) then
		return { hidden = true }
	end
	return nil
end)

astral.events.on(astral.Event.MessageFilter, function(message)
	if not message or message.from_me then
		return false
	end
	refresh_rules()
	if hidden_user(message.author_id) or hides_content(message.content or "") then
		return true
	end
	return astral.settings.values.replies and hidden_user(message.referenced_author_id) or false
end)

local function hides_fetched(message)
	if type(message) != "table" or type(message.author) != "table" then
		return false
	end
	if hidden_user(message.author.id) or (type(message.content) == "string" and hides_content(message.content)) then
		return true
	end
	local referenced = type(message.referenced_message) == "table" and message.referenced_message.author
	return astral.settings.values.replies and type(referenced) == "table" and hidden_user(referenced.id) or false
end

local pages = {}

local function with_page_size(url, size)
	if url:find("[?&]limit=") then
		return (url:gsub("([?&]limit=)%d+", $"%1{size}"))
	end
	return url .. (url:find("?", 1, true) and "&" or "?") .. "limit=" .. size
end

local function widen_page(request)
	local url = request.url or ""
	if url:find("[?&]around=") then
		return nil
	end
	local size = tonumber(url:match("[?&]limit=(%d+)")) or DEFAULT_PAGE
	if size >= WIDE_PAGE then
		return nil
	end
	pages[request.id] = { size = size, after = url:find("[?&]after=") != nil }
	return { url = with_page_size(url, WIDE_PAGE) }
end

local function trimmed(messages, page)
	if not page or #messages <= page.size then
		return messages
	end
	local first = page.after and #messages - page.size + 1 or 1
	local kept = astral.json.array()
	for index = first, first + page.size - 1 do
		kept[#kept + 1] = messages[index]
	end
	return kept
end

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = widen_page,
	response = function(request, response)
		local page = request.id and pages[request.id]
		if page then
			pages[request.id] = nil
		end
		if response.status != 200 then
			return nil
		end
		local messages = astral.json.decode(response.body)
		if type(messages) != "table" then
			return nil
		end
		refresh_rules()
		local visible = astral.json.array()
		for _, message in ipairs(messages) do
			if not hides_fetched(message) then
				visible[#visible + 1] = message
			end
		end
		local kept = trimmed(visible, page)
		if #kept == #messages then
			return nil
		end
		return { body = astral.json.encode(kept) }
	end,
})

astral.events.on(astral.Event.Gateway, function()
	astral.time.after(0, astral.ui.refresh)
	return nil
end, { "READY", "RELATIONSHIP_ADD", "RELATIONSHIP_UPDATE", "RELATIONSHIP_REMOVE" })
