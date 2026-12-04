local MAX_ATTACHMENTS = 10
local EDITABLE_TYPES = { [0] = true, [19] = true }
local VOICE_MESSAGE = 8192
local EXTENSIONS = { "png", "jpg", "jpeg", "gif", "webp", "heic", "mp4", "mov", "webm", "mp3", "m4a", "wav", "pdf", "txt", "zip", "json" }
local ICON = "res://ic_mana_attachment"
local t = astral.i18n.t

local function has_flag(flags, flag)
	return math.floor((tonumber(flags) or 0) / flag) % 2 == 1
end

local function editable(node)
	local message = node:message()
	local me = astral.discord.me()
	return type(message) == "table"
		and me != nil
		and type(message.author) == "table"
		and message.author.id == me
		and EDITABLE_TYPES[tonumber(message.type) or 0] == true
		and not has_flag(message.flags, VOICE_MESSAGE)
end

local function fail(step, id, detail)
	astral.log($"Failed to {step} for message {id}:", detail)
	astral.ui.toast(t("FAILED"))
end

local function attach(channel, id, uploaded, name)
	astral.discord.request({ method = "GET", path = $"/channels/{channel}/messages/{id}" }, function(response)
		local message = response.ok and astral.json.decode(response.body or "")
		if type(message) != "table" then
			return fail("read the message", id, response.status)
		end
		local attachments = {}
		for _, existing in ipairs(message.attachments or {}) do
			attachments[#attachments + 1] = { id = existing.id }
		end
		if #attachments >= MAX_ATTACHMENTS then
			return astral.ui.toast(t("FULL"))
		end
		attachments[#attachments + 1] = { id = uploaded.id, filename = name, uploaded_filename = uploaded.upload_filename }
		astral.discord.request({
			method = "PATCH",
			path = $"/channels/{channel}/messages/{id}",
			body = { attachments = attachments },
		}, function(edited)
			if not edited.ok then
				return fail("attach the upload", id, edited.status)
			end
			astral.ui.toast(t("ADDED"))
		end)
	end)
end

local function upload(channel, id, file)
	astral.ui.toast(t("UPLOADING"))
	astral.discord.request({
		method = "POST",
		path = $"/channels/{channel}/attachments",
		body = { files = { { id = "0", filename = file.name, file_size = #file.data, is_clip = false } } },
	}, function(response)
		local slots = response.ok and astral.json.decode(response.body or "")
		local slot = type(slots) == "table" and type(slots.attachments) == "table" and slots.attachments[1]
		if type(slot) != "table" or type(slot.upload_url) != "string" then
			return fail("reserve an upload", id, response.status)
		end
		astral.net.request({
			method = "PUT",
			url = slot.upload_url,
			headers = { ["content-type"] = "application/octet-stream" },
			body_base64 = astral.base64.encode(file.data),
			timeout_ms = 30000,
		}, function(put)
			if not put or not put.ok then
				return fail("upload the file", id, put and put.status)
			end
			attach(channel, id, slot, file.name)
		end)
	end)
end

astral.ui.message_action(t("ADD"), function(node)
	local channel, id = node.channel_id, node.message_id
	astral.files.pick(EXTENSIONS, function(file, reason)
		if not file then
			if reason and reason != "cancelled" then
				astral.ui.toast(t("UNAVAILABLE"))
			end
			return
		end
		upload(channel, id, file)
	end)
end, { icon = ICON, when = editable })
