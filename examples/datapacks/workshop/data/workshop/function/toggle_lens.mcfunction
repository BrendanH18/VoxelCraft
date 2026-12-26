# The advancement runs this as the player who used an interaction box.
# Re-arm the trigger and consume only this switch's most recent use.
advancement revoke @s only workshop:use_lens
execute unless dimension workshop:rooms/blue_floor run return 0
execute unless data entity @e[type=interaction,tag=workshop_lens,distance=..8,limit=1] interaction run return 0
data remove entity @e[type=interaction,tag=workshop_lens,distance=..8,limit=1] interaction
execute if block 3 64 0 ochre_froglight run data merge entity @e[type=item_display,tag=workshop_lens,distance=..8,limit=1] {Glowing:false,item:{id:"minecraft:amethyst_shard"}}
execute if block 3 64 0 ochre_froglight run data merge entity @e[type=text_display,tag=workshop_lens,distance=..8,limit=1] {text:{text:"Use the crystal",color:"aqua"}}
execute if block 3 64 0 ochre_froglight run return run setblock 3 64 0 waxed_cut_copper
execute unless block 3 64 0 waxed_cut_copper run return 0
data merge entity @e[type=item_display,tag=workshop_lens,distance=..8,limit=1] {Glowing:true,item:{id:"minecraft:nether_star"}}
data merge entity @e[type=text_display,tag=workshop_lens,distance=..8,limit=1] {text:{text:"Use the star",color:"gold"}}
setblock 3 64 0 ochre_froglight
