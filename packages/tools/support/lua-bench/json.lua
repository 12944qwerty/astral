local function encode(value)
	local kind = type(value)
	if kind == "table" then
		if #value > 0 then
			local items = {}
			for index = 1, #value do
				items[index] = encode(value[index])
			end
			return "[" .. table.concat(items, ",") .. "]"
		end
		local keys = {}
		for key in pairs(value) do
			keys[#keys + 1] = key
		end
		table.sort(keys)
		local fields = {}
		for index = 1, #keys do
			fields[index] = string.format("%q:%s", keys[index], encode(value[keys[index]]))
		end
		return "{" .. table.concat(fields, ",") .. "}"
	elseif kind == "string" then
		return string.format("%q", value)
	end
	return tostring(value)
end
local message = { id = "1", author = { id = "2", username = "astral", roles = { "a", "b", "c" } }, content = "hello world", embeds = { { title = "t", fields = { { name = "n", value = "v" } } } } }
local started = os.clock()
local total = 0
for _ = 1, 20000 do
	total = total + #encode(message)
end
assert(total > 0)
print(string.format("%.2f", (os.clock() - started) * 1000))
