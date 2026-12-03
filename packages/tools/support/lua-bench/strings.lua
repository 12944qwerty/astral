local started = os.clock()
for round = 1, 20 do
	local parts = {}
	for index = 1, 20000 do
		parts[#parts + 1] = string.format("%d:%s", index, string.rep("x", index % 8))
	end
	local joined = table.concat(parts, ",")
	assert(#joined > 0 and round > 0)
end
print(string.format("%.2f", (os.clock() - started) * 1000))
