local started = os.clock()
for round = 1, 10 do
	local values = {}
	local seed = round
	for index = 1, 50000 do
		seed = (seed * 1103515245 + 12345) % 2147483648
		values[index] = { id = seed, name = "item" .. index }
	end
	table.sort(values, function(left, right)
		return left.id < right.id
	end)
	assert(values[1].id <= values[#values].id)
end
print(string.format("%.2f", (os.clock() - started) * 1000))
