local TIMEOUT_MS = 15000

local function encode(text)
	return (tostring(text):gsub("[^%w%-%._~]", |character| -> string.format("%%%02X", character:byte())))
end

local function query(params)
	local parts = {}
	for _, pair in ipairs(params) do
		parts[#parts + 1] = $"{pair[1]}={encode(pair[2])}"
	end
	return table.concat(parts, "&")
end

local function json(url, headers, callback)
	astral.net.request({ url = url, headers = headers, timeout_ms = TIMEOUT_MS }, function(response)
		if not response or response.status != 200 or type(response.body) != "string" then
			callback(nil, response and response.status)
			return
		end
		local ok, decoded = pcall(astral.json.decode, response.body)
		callback(ok and decoded or nil)
	end)
end

local function ttl_cache(ttl_ms)
	local entries = {}
	local cache = {}
	function cache.has(key)
		local entry = entries[key]
		if entry and entry.expires > astral.time.now_ms() then
			return true
		end
		entries[key] = nil
		return false
	end
	function cache.get(key)
		return cache.has(key) and entries[key].value or nil
	end
	function cache.set(key, value)
		entries[key] = { value = value, expires = astral.time.now_ms() + ttl_ms }
	end
	function cache.clear()
		entries = {}
	end
	return cache
end

return { encode = encode, query = query, json = json, ttl_cache = ttl_cache }
