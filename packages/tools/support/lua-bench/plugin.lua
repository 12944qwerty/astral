local messages = {}
for index = 1, 5000 do
	messages[index] = { id = tostring(index), author = { username = "user" .. (index % 50), roles = { index % 7, index % 11 } }, content = string.rep("word ", index % 30) }
end
local function decorate(message)
	local labels = {}
	for _, role in ipairs(message.author.roles) do
		if role > 3 then
			labels[#labels + 1] = { text = "role " .. role, color = role * 4096 }
		end
	end
	local words = select(2, message.content:gsub("%S+", ""))
	if words > 20 then
		labels[#labels + 1] = { text = words .. " words" }
	end
	return labels
end
local started = os.clock()
local count = 0
for _ = 1, 20 do
	for index = 1, #messages do
		count = count + #decorate(messages[index])
	end
end
assert(count > 0)
print(string.format("%.2f", (os.clock() - started) * 1000))
