# Set up a light switch three blocks east of the arrival point.
execute unless dimension workshop:rooms/blue_floor run return 0
execute unless block 3 64 0 air run return 0
execute if entity @e[tag=workshop_lens,distance=..8] run return 0
setblock 3 64 0 waxed_cut_copper keep
summon item_display 3.5 65.6 0.5 {Tags:["workshop_lens"],item:{id:"minecraft:amethyst_shard"},billboard:"vertical",brightness:{block:15,sky:15},glow_color_override:16766777}
summon text_display 3.5 66.4 0.5 {Tags:["workshop_lens"],text:{text:"Use the crystal",color:"aqua"},billboard:"center",shadow:true,brightness:{block:15,sky:15}}
summon interaction 3.5 65 0.5 {Tags:["workshop_lens"],width:1f,height:1.25f,response:true}
