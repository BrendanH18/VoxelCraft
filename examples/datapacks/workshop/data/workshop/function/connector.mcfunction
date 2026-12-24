# Replace only the copper cap of the original lantern with a named connector.
# Save the lantern again, then use /place jigsaw workshop:lanterns workshop:cap 1 12 70 4
execute if dimension workshop:rooms/blue_floor if block 5 69 4 waxed_cut_copper run setblock 5 69 4 jigsaw[orientation=up_north]{name:"workshop:cap",final_state:"minecraft:waxed_cut_copper"}
