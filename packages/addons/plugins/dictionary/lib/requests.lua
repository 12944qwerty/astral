local TIMEOUT_MS = 15000

local function encode(value)
	return (tostring(value):gsub("[^%w%-%._~]", |character| -> string.format("%%%02X", character:byte())))
end

local function json(url, callback)
	astral.net.request({ url = url, headers = { accept = "application/json" }, timeout_ms = TIMEOUT_MS }, function(response)
		if not response or response.status != 200 or type(response.body) != "string" then
			callback(nil)
			return
		end
		local ok, decoded = pcall(astral.json.decode, response.body)
		callback(ok and decoded or nil)
	end)
end

return { encode = encode, json = json }
