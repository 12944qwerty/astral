local OPTIMISTIC_ROW_DELAY_MS = 150
local PREVIEW_SIZE = 80
local PREVIEW_LIFT = 64
local STICKER_SIZE = 76
local FRAME_RADIUS = 12
local STICKER_RADIUS = 8
local FRAME_BACKGROUND = "#2B2D31"
local FRAME_BORDER = 0x14FFFFFF
local MEDIA = "https://media.discordapp.net/stickers/"
local FORMAT_APNG, FORMAT_LOTTIE, FORMAT_GIF = 2, 3, 4

local formats = {}

local staged = {}
local staged_replies = {}
local sending = {}
local direct_nonces = {}
local retries = {}
local sequence = 0
local pending = {}

local function learn_format(id)
	if formats[id] ~= nil then
		return
	end
	formats[id] = false
	pcall(function()
		astral.discord.request({ path = "/stickers/" .. id }, function(response)
			local ok, sticker = pcall(astral.json.decode, response and response.ok and response.body or "")
			formats[id] = ok and type(sticker) == "table" and math.tointeger(sticker.format_type) or false
			astral.ui.refresh()
		end)
	end)
end

local function sticker_node(id)
	learn_format(id)
	local format = formats[id]
	local node = { width = STICKER_SIZE, height = STICKER_SIZE, radius = STICKER_RADIUS, fixed = true }
	if format == FORMAT_LOTTIE then
		node.type = astral.InsertNodeType.Lottie
		node.uri = MEDIA .. id .. ".json"
		return node
	end
	node.type = astral.InsertNodeType.Image
	if format == FORMAT_GIF then
		node.icon = MEDIA .. id .. ".gif?size=160"
		node.animated = true
	elseif format == FORMAT_APNG then
		node.icon = MEDIA .. id .. ".png?size=160"
		node.animated = true
	else
		node.icon = MEDIA .. id .. ".webp?size=160&quality=lossless"
	end
	return node
end

local function stickers_in(channel_id)
	staged[channel_id] = staged[channel_id] or {}
	return staged[channel_id]
end

local function stage(channel_id, sticker_ids)
	local stickers = stickers_in(channel_id)
	for _, id in ipairs(sticker_ids) do
		local known = false
		for _, existing in ipairs(stickers) do
			known = known or existing == id
		end
		if not known then
			stickers[#stickers + 1] = id
		end
	end
	astral.ui.refresh()
end

local function unstage(channel_id, index)
	local stickers = stickers_in(channel_id)
	table.remove(stickers, index)
	if #stickers == 0 then
		staged_replies[channel_id] = nil
	end
	astral.ui.refresh()
end

local function cancel_picker_send(message, channel_id)
	local nonce = type(message.nonce) == "string" and message.nonce
		or (math.type(message.nonce) == "integer" and tostring(message.nonce) or nil)
	if nonce then
		astral.time.after(OPTIMISTIC_ROW_DELAY_MS, function()
			astral.gateway.dispatch("MESSAGE_DELETE", { id = nonce, channel_id = channel_id })
		end)
	end
	return { status = 204 }
end

local function attach_staged(request, message, channel_id)
	local stickers = stickers_in(channel_id)
	if #stickers == 0 then
		return nil
	end
	local ids = astral.json.array()
	for _, id in ipairs(type(message.sticker_ids) == "table" and message.sticker_ids or {}) do
		ids[#ids + 1] = id
	end
	for _, id in ipairs(stickers) do
		ids[#ids + 1] = id
	end
	message.sticker_ids = ids
	pending[request.id] = { channel_id = channel_id, stickers = stickers }
	staged[channel_id] = {}
	astral.ui.refresh()
	return { body = astral.json.encode(message) }
end

astral.events.on(astral.Event.StickerPick, function(pick)
	stage(pick.channel_id, { pick.sticker_id })
	pcall(astral.ui.focus_composer)
	return true
end)

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = function(request)
		local channel_id = request.path:match("/channels/(%d+)/messages")
		local message = astral.json.decode(request.body or "")
		if not channel_id or type(message) ~= "table" then
			return nil
		end
		if direct_nonces[message.nonce] then
			return nil
		end
		if type(message.sticker_ids) == "table" and #message.sticker_ids > 0 then
			local reference = message.message_reference
			if type(reference) == "table" then
				staged_replies[channel_id] = {
					message_reference = reference,
					allowed_mentions = type(message.allowed_mentions) == "table" and message.allowed_mentions or nil,
				}
			else
				staged_replies[channel_id] = nil
			end
			stage(channel_id, message.sticker_ids)
			return cancel_picker_send(message, channel_id)
		end
		return attach_staged(request, message, channel_id)
	end,
	response = function(request, response)
		local sent = pending[request.id]
		pending[request.id] = nil
		if sent and ((response.status or 0) < 200 or response.status >= 300) then
			stage(sent.channel_id, sent.stickers)
		end
		return nil
	end,
})

local function show_staged_send(channel_id)
	local stickers = channel_id and staged[channel_id]
	return stickers and #stickers > 0 and astral.ui.can_send_staged()
end

local function next_nonce()
	sequence = (sequence + 1) % 4096
	return tostring(((astral.time.now_ms() - 1420070400000) << 22) | sequence)
end

local function send_stickers(channel_id)
	if not show_staged_send(channel_id) or sending[channel_id] then
		return
	end
	local stickers = staged[channel_id]
	local ids = astral.json.array()
	for index, id in ipairs(stickers) do
		ids[index] = id
	end
	local key = table.concat(ids, ",")
	local retry = retries[channel_id]
	local nonce = next_nonce()
	if retry and retry.key == key then
		nonce = retry.nonce
	end
	direct_nonces[nonce], sending[channel_id] = true, true
	staged[channel_id] = {}
	astral.ui.refresh()
	local function finished(response)
		direct_nonces[nonce], sending[channel_id] = nil, nil
		if not response or not response.ok then
			retries[channel_id] = { key = key, nonce = nonce }
			stage(channel_id, stickers)
			astral.ui.toast(astral.i18n.t("STICKER_SEND_FAILED"))
		else
			retries[channel_id] = nil
			staged_replies[channel_id] = nil
			astral.ui.refresh()
		end
	end
	local ok = pcall(function()
		local reply = staged_replies[channel_id]
		local body = { content = "", sticker_ids = ids, nonce = nonce, enforce_nonce = true }
		if reply then
			body.message_reference = reply.message_reference
			body.allowed_mentions = reply.allowed_mentions
		end
		astral.discord.request({
			method = "POST",
			path = "/channels/" .. channel_id .. "/messages",
			body = body,
		}, finished)
	end)
	if not ok then
		finished()
	end
end

astral.ui.patch("Record Voice Message", function(node)
	if show_staged_send(node.channel_id) then
		return { hidden = true }
	end
end)

astral.ui.insert({ id = "composer.expressions", path = "^^^" }, function(node)
	if not show_staged_send(node.channel_id) then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		text = astral.i18n.t("SEND_STICKER"),
		width = 36,
		height = 36,
		radius = 8,
		fixed = true,
		row = true,
		justify = astral.Justify.Center,
		align = astral.Align.Center,
		background = 0xFF5865F2,
		action = "send_" .. node.channel_id,
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_send_message",
				width = 20,
				height = 20,
				color = 0xFFFFFFFF,
			},
		},
	}
end, function(node, action)
	if node.channel_id and action == "send_" .. node.channel_id then
		send_stickers(node.channel_id)
	end
end)

astral.ui.insert({ id = "composer-floating" }, function(node)
	local stickers = node.channel_id and staged[node.channel_id] or nil
	if not stickers or #stickers == 0 then
		return nil
	end
	local previews = {}
	for index, id in ipairs(stickers) do
		previews[#previews + 1] = {
			type = astral.InsertNodeType.View,
			text = astral.i18n.t("REMOVE_STICKER_PREVIEW"),
			background = FRAME_BORDER,
			radius = FRAME_RADIUS,
			padding = 1,
			width = PREVIEW_SIZE,
			height = PREVIEW_SIZE,
			fixed = true,
			margin = { 8, 0, 0, 0 },
			action = "remove_" .. index,
			children = {
				{
					type = astral.InsertNodeType.View,
					background = FRAME_BACKGROUND,
					radius = FRAME_RADIUS - 1,
					fill = true,
					fill_height = true,
					justify = astral.Justify.Center,
					align = astral.Align.Center,
					children = { sticker_node(id) },
				},
			},
		}
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		fill = true,
		justify = astral.Justify.End,
		absolute = true,
		padding = { 16, 0, 16, 0 },
		margin = { 0, -PREVIEW_LIFT, 0, 0 },
		position = astral.InsertPosition.Start,
		children = previews,
	}
end, function(node, action)
	local index = tonumber(action:match("^remove_(%d+)$"))
	if index and node.channel_id then
		unstage(node.channel_id, index)
	end
end)
