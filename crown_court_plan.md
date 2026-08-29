# Crown & Court — Card Mini-Game Design Plan

## 1. Concept Overview

**Crown & Court** is a collectible card mini-game within the visual novel *Slave Harem*. The player earns cards based on women and other characters encountered throughout the story, builds a deck, and competes in short tactical matches.

The design combines:

- The round-based bluffing and passing decisions of *Gwent*
- The collection appeal and character identity of *Pokémon*-style card games
- The relationships, rivalries, factions, and hierarchy of the visual novel
- A low-complexity ruleset suitable for players who primarily came for the visual novel

The card game should support the main story rather than overwhelm it.

### Design goals

- A normal match should last approximately **4–6 minutes**
- A close three-round match should remain below **8 minutes**
- The game should be understandable after one tutorial match
- Most cards should have only one special ability
- Card strength should come from deck synergy and timing, not complicated chains
- Characters should feel mechanically connected to their personalities, factions, and relationships
- The Leader and Harem Queen should visibly represent the current state of the protagonist's harem

---

## 2. Match Structure

A match is played as a best-of-three contest. The first player to win two rounds wins the match.

### Deck contents

Each deck contains:

- **16 Character cards**
- **1 Leader card**
- **1 Harem Queen card**

The Leader and Harem Queen do not count toward the 16-card deck limit.

There are no one-use Plot, Event, Spell, Item, or Action cards. Every card in the main deck represents a character. Special effects are attached directly to characters.

### Opening hand

At the beginning of the match:

1. Each player draws seven Character cards.
2. Each player may replace up to two cards.
3. Replaced cards return to the deck.
4. The deck is shuffled after replacements.

Before rounds two and three, each player draws one additional card.

### Turn options

On a turn, a player chooses one action:

1. Play one Character card.
2. Activate the Leader's once-per-match ability.
3. Deploy the Harem Queen, if her deployment requirement has been met and she has not already been deployed this match.
4. Pass for the remainder of the round.

Once a player passes, that player cannot act again during the current round.

### Winning a round

A round ends when:

- Both players have passed, or
- Every player who has not passed has completed five turns

After one player passes, the other player continues alone until passing or completing a fifth turn. Passing is itself that player's action for the turn.

The player with the highest total Strength on the board wins the round.

A tied round awards neither player a round win. The match ends immediately when a player wins a second round. If neither player has two round wins after the third round, the player with more round wins wins the match. If both players have the same number of round wins, the player with the higher total printed Strength remaining in hand wins the match. If that is also tied, the match ends in a draw. A true match draw should therefore be rare, but remains possible when the final board and remaining hands are equal or empty.

Most cards are discarded after the round. Cards with the **Persistent** perk may remain in play.

---

## 3. The Board

The board has two rows.

### The Court

The Court represents public status, charisma, reputation, political influence, social confidence, performance, and spectacle.

Characters such as nobles, celebrities, public figures, performers, diplomats, and social manipulators often prefer this row.

### The Inner Circle

The Inner Circle represents trust, loyalty, intimacy, protection, planning, personal influence, and emotional connection.

Characters such as close partners, confidantes, bodyguards, advisers, childhood friends, and intellectuals often prefer this row.

### Row preference

Most Character cards may be played in either row.

Some cards have a preferred row. Their ability may become stronger, or activate only, when played in that row.

This creates meaningful placement decisions without introducing combat or health. Movement and targeting occur only when a Character or Leader ability explicitly permits them; players cannot freely move or attack with cards.

---

## 4. Card Anatomy

Every Character card contains:

- Character name
- Card title or story version
- Artwork
- Rarity
- Base Strength
- Personality
- Faction
- Preferred row, if any
- One primary ability or perk
- Prestige cost
- Relationship tags, where relevant

### Example card

**Lin, Student Council Organizer**

- Rarity: Common
- Strength: 4
- Personality: Heart
- Faction: Plebeian
- Preferred row: Inner Circle
- Prestige: 4
- Ability — **Bond:** Gain +2 Strength if another Heart card is in the Court.

A card should normally contain no more than one primary ability. Rare exceptions may combine a simple passive perk with a straightforward deployment effect.

---

## 5. Personality Types

Every Character card has one Personality. Personality represents how the character behaves within relationships and social competition.

### Heart

Heart characters are loyal, supportive, sincere, affectionate, and emotionally perceptive.

Heart decks focus on strengthening allies, protecting important cards, and rewarding stable relationships.

Typical mechanics:

- Bond
- Devotion
- Protection
- Recovery
- Harem Queen support

### Flame

Flame characters are passionate, competitive, assertive, impulsive, and proud.

Flame decks gain power through rivalry, risk-taking, and overt competition.

Typical mechanics:

- Rivalry
- Jealousy
- Strength contests
- Self-boosting
- Punishing stronger cards

### Star

Star characters are popular, elegant, confident, charismatic, and socially influential.

Star decks specialize in the Court and often strengthen an entire row.

Typical mechanics:

- Court-wide boosts
- Reputation bonuses
- Faction coordination
- Strength based on the number of allies
- Public disruption

### Moon

Moon characters are clever, mysterious, strategic, secretive, and manipulative.

Moon decks specialize in control, information, repositioning, and limiting enemy abilities.

Typical mechanics:

- Moving cards between rows
- Disabling abilities
- Revealing cards
- Weakening selected targets
- Copying or redirecting effects

### No universal weakness chart

There is no permanent Heart-beats-Flame or Moon-beats-Star system.

Personality interactions are created through individual card abilities. This keeps the game readable and allows characters to break stereotypes.

---

## 6. Factions

Every Character card belongs to exactly one Faction.

Personality describes **how a character behaves**. Faction describes **the canonical House, Inner Sanctum status, or outside social caste to which the character belongs**.

The six card-game Factions are:

- Leonis
- Draconis
- Serpentis
- Ursus
- Plebeian
- Sanctum

Faction and Personality are independent. A Leonis character may be Heart, Flame, Star, or Moon.

Faction assignment follows the character's canonical place in the world:

- A character with a canonical Ardulin House belongs to that House: Leonis, Draconis, Serpentis, or Ursus. This includes House leaders, students, graduates, staff, and former members whose canonical House remains known.
- A member of the Inner Sanctum who did not attend Ardulin and has no canonical Ardulin House belongs to Sanctum for card-game purposes.
- Anyone who is neither a member of the Inner Sanctum nor a current or former Ardulin student belongs to Plebeian.
- Ministries, employers, service relationships, family affinities, and friendships do not create a second Faction. Use the character's actual House or status. For example, Karina and Freddy are Draconis, Rose is Leonis, and Elena is Draconis despite her Serpentis family connection.

A deck may mix factions, but focused decks receive stronger synergy.

### Leonis

Leonis represents strength, perseverance, martial discipline, honor, and principled resistance to slavery.

Likely mechanical identity:

- Highest base Strength
- Strengthening individual allies
- Resisting control, forced movement, and sacrifice effects
- Rewarding honorable contests and direct play
- Growing stronger when outnumbered
- Protecting vulnerable allies from domination
- Reliable Strength without deceptive effects

Example faction perk:

> **Valiant:** Gain +2 if the opponent controls more Characters in this row.

### Draconis

Draconis represents tradition, lineage, dominion, wealth, decadence, cruelty, and the belief that the strong have the right to rule and enslave.

Likely mechanical identity:

- High base Strength
- Formal hierarchy and lineage synergy
- Rivalry and dominance
- Sacrificing or exploiting weaker allies for greater power
- Punishing passive opponents
- Bonuses for controlling the strongest Character

Example faction perk:

> **Dominion:** Gain +2 if this is the strongest allied Character after deployment.

### Serpentis

Serpentis represents religious devotion, Blood purity, priestly authority, ritual, and hostility toward half-bloods and plebeians.

Likely mechanical identity:

- Bonuses for pure Serpentis rows or decks
- Blood and devotion effects
- Ritual effects with strict conditions
- Censuring or disabling cards that violate a stated condition
- Punishing mixed-Faction combinations
- Powerful synergy balanced by inflexibility

Example faction perk:

> **Purity:** Gain +2 if every other allied Character in this row is Serpentis.

### Ursus

Ursus represents law, order, knowledge, scholarship, sorcery, astronomy, and deliberate long-term planning.

Likely mechanical identity:

- Inspecting or arranging future draws
- Rewarding orderly play sequences
- Protecting carefully constructed combinations
- Inner Circle planning bonuses
- Slow, dependable Strength growth
- Limited recovery based on knowledge or preparation

Example faction perk:

> **Calculated:** Gain +2 if the previously played allied Character had lower printed Strength.

### Plebeian

Plebeian represents people outside both Ardulin and the Inner Sanctum: ordinary life, adaptability, street knowledge, work, friendship, and strength in numbers.

Likely mechanical identity:

- Low Prestige costs
- Filling the board efficiently
- Bonuses for varied Personalities
- Bonuses for multiple Plebeian cards
- Flexible row placement
- Turning ordinary cards into strong combinations

Example faction perk:

> **Solidarity:** Gain +1 for each other Plebeian card in this row, up to +3.

### Sanctum

Sanctum represents members of the Inner Sanctum who did not attend Ardulin and therefore do not belong to an Ardulin House. It covers institutional authority, ministries, ancient offices, ritual power, and supernatural influence outside the four school Houses.

Likely mechanical identity:

- Powerful abilities with drawbacks
- Decrees, offices, and institutional authority
- Marking cards or creating delayed effects
- Converting or suppressing enemy bonuses
- Returning from the discard pile
- Harem Queen-focused devotion or usurpation

Example faction perk:

> **Decree:** On deployment, strengthen one other Sanctum ally by 2.

### Faction balance principle

No faction should be inherently stronger than another.

Each faction should have:

- One clear strength
- One understandable limitation
- Several viable Personality combinations
- At least two distinct deck archetypes
- Characters who bend or subvert the faction's normal style

---

## 7. Leader Card

The Leader represents the protagonist.

The Leader remains beside the board and does not contribute normal Strength.

Each Leader version provides:

- One passive effect
- One ability usable once per match

Different Leader versions can be unlocked through story choices and protagonist development.

### The Charmer

**Passive:** The first Character played in the Court each round gains +1 Strength.

**Active:** Strengthen two allied Characters by 2.

### The Strategist

**Passive:** Before drawing at the start of rounds two and three, look at the top two cards and choose which one to draw.

**Active:** Return one allied Character other than the Harem Queen to the player's hand.

### The Protector

**Passive:** The Harem Queen cannot be weakened below her printed Strength.

**Active:** Protect one allied row from enemy abilities until the player's next turn.

### The Rogue

**Passive:** The first Moon card played each round gains +1 Strength.

**Active:** Move one enemy Character to the opposite row and weaken it by 2.

### The Unifier

**Passive:** The first Character from a new Faction played each round gains +1 Strength.

**Active:** Choose one allied Character. It counts as every allied Faction until the end of the round.

### Leader progression

Leader variants should reflect the protagonist becoming more charming, protective, calculating, authoritative, diplomatic, ruthless, or devoted to a faction.

Leader upgrades should create alternate strategies rather than simple numerical superiority.

---

## 8. Harem Queen Card

The Harem Queen represents the current highest-ranking woman in the protagonist's harem.

This is a card-game and harem role. It is unrelated to the Queen nominees or prospective brides in Ardulin's King Competition. A woman being a King Competition nominee does not automatically make her the player's Harem Queen, and becoming Harem Queen does not make her a King Competition nominee.

The Harem Queen is visible beside the Leader from the beginning of the match. She is not part of the opening hand and may be deployed after the player has played at least two other Character cards during the match.

The Harem Queen may be deployed only once per match. After the round in which she is deployed, she is discarded like a normal Character unless her own ability explicitly says otherwise.

Every Harem Queen has:

- High base Strength, usually 7–9
- A Personality
- A Faction
- A unique Harem Presence ability
- A defensive perk
- A preferred row, where appropriate

### Example Harem Queen

**Rose, Household Matriarch**

- Strength: 8
- Personality: Heart
- Faction: Leonis
- Preferred row: Inner Circle
- Prestige: Not counted

**Harem Presence:** The first Leonis or Heart Character played each round gains +1 Strength.

**Matriarch:** A single enemy ability cannot weaken Rose by more than 2.

### Harem Queen design goals

The Harem Queen should:

- Be powerful without automatically deciding a round
- Shape the deck's identity
- Reward cards that reflect her Personality or Faction
- Create a meaningful decision about when to deploy her
- Encourage the player to experiment with different harem hierarchies

### Harem Queen succession

A woman becomes eligible to serve as Harem Queen through story progress.

Possible requirements include:

- Reaching a high relationship level
- Completing her main character arc
- Receiving a formal commitment from the protagonist
- Winning or resolving a succession event
- Gaining enough influence within the harem
- Being selected by the player after multiple women qualify

Changing the Harem Queen may trigger story reactions from the previous Harem Queen, her rivals, her friends, members of opposing factions, and characters who approve or disapprove of the new hierarchy.

---

## 9. Character Abilities and Special Perks

There are no one-use Plot cards. All tactical effects come from Character cards.

Some cards provide an effect when deployed. Others possess a passive perk, an ongoing row effect, a defensive trait, or an ability triggered by another character.

### Bond

Activates when a compatible ally is present. Compatibility may be based on Personality, Faction, a named character, a shared relationship tag, or row placement.

> Gain +2 if another Heart Character is in play.

### Rivalry

Rewards competition between allies or against an enemy.

> Gain +2 if another allied Flame Character has greater Strength.

### Devotion

Rewards loyalty to the Harem Queen, Leader, or faction.

> When the Harem Queen is deployed, strengthen this Character by 2.

### Jealousy

Provides power with a drawback or disruptive side effect.

> When played beside the Harem Queen, gain +3 and weaken the lowest-Strength ally in the row by 1.

### Entrust

Transfers value when a card leaves play.

> When discarded, strengthen the Harem Queen by 1.

### Reunion

Activates when characters with an established story connection meet.

> If the named Character is already in play, both Characters gain +2.

### Protected

The card cannot be targeted by the next hostile ability that would affect it. After blocking one effect, Protected is removed.

### Unyielding

The card cannot be weakened below its printed Strength.

This perk should be rare and usually associated with Leonis, Harem Queens, or major story characters.

### Veiled

The card cannot be selected by enemy abilities while another allied Character is in the same row.

This suits Sanctum officials, hidden characters, or politically protected figures.

### Immune

The card is invulnerable to a clearly defined category of effects.

Examples:

- Immune to movement
- Immune to ability disabling
- Immune to Sanctum effects
- Immune to effects originating from the Court
- Immune while in the Inner Circle

Cards should not have blanket immunity to everything.

### Command

Affects allied cards in a row.

> Other Leonis Characters in this row gain +1.

Only one copy of the same Command effect may apply to a card at a time unless explicitly stated otherwise.

### Intimidate

Affects enemy cards in a row.

> Enemy Characters in the Inner Circle lose 1 Strength while this Character remains in play.

### Disrupt

Temporarily disables another card's ability.

> Disable the ability of one enemy Character until the end of the round.

A disabled card retains its Strength, Personality, Faction, and row.

### Move

Moves a Character between the Court and Inner Circle.

> Move one enemy Character from the Inner Circle to the Court.

Movement may interrupt row-based bonuses but does not retrigger deployment abilities.

### Inspire

Strengthens another Character when a condition is met.

> Whenever another Plebeian Character enters this row, strengthen it by 1.

### Persistent

Allows a card to remain on the board after a round.

Persistent cards should normally lose some Strength between rounds or have a modest base Strength.

> Remain in play after the round, then weaken self by 2.

### Recall

Returns a card from the board to the player's hand.

> On deployment, return one allied Common Character to the player's hand.

Recall enables reuse but costs tempo because the returned Character must be played again.

### Resurgence

Returns a card from the discard pile.

> When the Harem Queen is deployed, return one Common Ursus Character from the discard pile to the Inner Circle.

Resurgence should be limited to avoid repetitive loops.

---

## 10. Ability Complexity Rules

To keep the game no more complex than *Gwent*:

- Most Common cards have either no ability or one short ability
- Most Rare cards have one conditional ability
- Epic cards may have one stronger or more unusual ability
- Legendary cards may combine one passive perk with one deployment effect
- A card should rarely reference more than two traits
- Effects should use fixed values rather than calculations whenever possible
- Cards should not create tokens unless testing proves tokens are necessary
- Cards should not have activated abilities that must be manually used every turn
- Deployment effects do not trigger again when a card is moved
- Ability chains should resolve automatically
- No card should require tracking counters beyond current Strength
- Immunities must name the exact effect category they prevent

The player should be able to understand a card after reading it once.

---

## 11. Rarity

Rarity represents mechanical complexity, collectibility, and narrative importance. It does not represent a woman's attractiveness, worth, or importance to the protagonist.

| Rarity | Typical Strength | Primary role |
|---|---:|---|
| Common | 3–5 | Simple and dependable |
| Rare | 4–6 | Conditional synergy |
| Epic | 5–7 | Strong archetype support |
| Legendary | 6–9 | Unique or deck-defining |

### Multiple versions of one character

A character may have several cards representing different moments in her story.

Example progression:

- **Casual Encounter** — Common
- **First Date** — Rare
- **Trusted Confidante** — Epic
- **Faction Champion** — Legendary
- **Harem Queen** — Harem Queen version

Only one version of a named character may be included in a deck unless a special game mode explicitly allows otherwise.

If a named character is selected as the Harem Queen, no Character-card version of that same character may be included in the main deck.

---

## 12. Prestige and Deck Construction

Cards have a Prestige cost used only during deck construction. There is no mana or energy resource during a match.

Suggested Prestige ranges:

| Rarity | Prestige |
|---|---:|
| Common | 3–5 |
| Rare | 5–7 |
| Epic | 8–10 |
| Legendary | 11–14 |

A standard deck has a maximum of **90 Prestige**.

### Suggested deck limits

- 16 Character cards
- 1 Leader
- 1 Harem Queen
- Maximum two copies of a Common card
- Maximum two copies of a Rare card
- Maximum one copy of an Epic card
- Maximum one copy of a Legendary card
- Maximum one version of each named character
- Leader and Harem Queen do not consume Prestige

### Faction deck-building options

Two possible faction rules should be tested.

#### Open deck model

Players may combine all six factions freely. Focused decks are encouraged through synergy rather than hard restrictions.

Advantages:

- Easy experimentation
- More character freedom
- Better fit for a harem containing women from many backgrounds

#### Affiliation model

The Harem Queen's printed Faction becomes the deck's Primary Faction.

A deck may contain:

- Any number of Primary Faction cards
- Plebeian cards without restriction
- A limited number of cards from other factions

Advantages:

- Stronger deck identity
- Easier faction balancing
- Makes the Harem Queen more strategically important

The Open deck model is recommended for the first prototype because it is easier for visual novel players to understand.

---

## 13. Sample Cards

These are canon-character illustrations for the wider card pool. Cards used in the first prototype may simplify these abilities to fit the smaller prototype keyword list.

### Sara, Attentive Family Maid

- Rarity: Common
- Strength: 4
- Personality: Heart
- Faction: Plebeian
- Preferred row: Inner Circle
- Prestige: 4

**Organize:** Strengthen the next Character played by 1.

### Elanor, Draconis Challenger

- Rarity: Rare
- Strength: 5
- Personality: Flame
- Faction: Draconis
- Preferred row: Either
- Prestige: 6

**Rivalry:** If the strongest allied Character has more Strength than Elanor, strengthen Elanor by 2.

### Joy Emrick, Resolute Prefect

- Rarity: Epic
- Strength: 6
- Personality: Flame
- Faction: Leonis
- Preferred row: Court
- Prestige: 9

**Command:** Other Leonis Characters in the Court gain +1.

### Beau Carrefour, Keeper of Blood Law

- Rarity: Epic
- Strength: 5
- Personality: Moon
- Faction: Serpentis
- Preferred row: Court
- Prestige: 9

**Censure:** On deployment, disable the ability of one enemy Plebeian Character until the end of the round.

### Eva Haagen, Trapped Scholar

- Rarity: Legendary
- Strength: 7
- Personality: Moon
- Faction: Ursus
- Preferred row: Inner Circle
- Prestige: 12

**Prepared Devotion:** When the Harem Queen is deployed, give her Protected and strengthen her by 1.

### Amy, Party Spark

- Rarity: Rare
- Strength: 4
- Personality: Star
- Faction: Plebeian
- Preferred row: Court
- Prestige: 6

**Solidarity:** Gain +1 for each other Plebeian Character in this row, up to +3.

### Circe Execator, Defense Minister

- Rarity: Epic
- Strength: 6
- Personality: Moon
- Faction: Sanctum
- Preferred row: Court
- Prestige: 9

**Decree:** On deployment, strengthen one other Sanctum ally by 2.

### Aria Carrefour, Dutiful Nominee

- Rarity: Rare
- Strength: 5
- Personality: Heart
- Faction: Serpentis
- Preferred row: Court
- Prestige: 7

**Purity:** Gain +2 if every other allied Character in this row is Serpentis.

### Simone Nightingale, Keeper of Order

- Rarity: Epic
- Strength: 6
- Personality: Moon
- Faction: Ursus
- Preferred row: Inner Circle
- Prestige: 8

**Order:** The first allied Character in this row that would be weakened is not weakened.

### Karina Blackwood, Draconis Mistress

- Rarity: Legendary
- Strength: 7
- Personality: Flame
- Faction: Draconis
- Preferred row: Court
- Prestige: 12

**Exploit Weakness:** If the opponent has passed when Karina is deployed, gain +3.

---

## 14. Example Deck Archetypes

### The Honored Guard

Primary traits: Leonis, Heart or Flame, honorable contests, and Harem Queen protection.

Game plan: Build dependable individual strength, protect vulnerable allies and the Harem Queen, and resist control or forced sacrifice.

Weakness: Direct, principled play can be predictable and may offer less hand or board manipulation.

### The Inner Circle

Primary traits: Ursus, Moon or Heart, planning, and orderly growth.

Game plan: Build a carefully sequenced Inner Circle, improve future draws, and accumulate dependable value over several rounds.

Weakness: May lack explosive Strength and direct disruption.

### The Blood Covenant

Primary traits: Serpentis, Moon or Heart, purity, ritual, and conditional ability disabling.

Game plan: Build pure rows, reward Blood devotion, and censure cards that violate strict Faction conditions.

Weakness: Strict purity conditions make mixed-Faction play awkward and vulnerable to disruption.

### The Rising Flame

Primary traits: Draconis, Flame, Rivalry, dominance, and exploitation.

Game plan: Establish the strongest Character, exploit weaker allies or passive opponents, and convert hierarchy into overwhelming Strength.

Weakness: Can overcommit and run out of cards in later rounds.

### Strength in Numbers

Primary traits: Plebeian, mixed Personalities, low Prestige, and broad synergy.

Game plan: Play efficient cards and gain bonuses from having several characters in the same row.

Weakness: Vulnerable to row-wide weakening and Intimidate effects.

### The Inner Sanctum

Primary traits: Sanctum, Moon or Star, decrees, institutional authority, protection, and suppression.

Game plan: Use high-impact decrees to protect a central Harem Queen or Sanctum authority and suppress key enemy bonuses.

Weakness: Strong institutional effects tend to be conditional, expensive, or attached to modest-Strength cards.

---

## 15. Card Acquisition

Major relationship cards should be earned through story and character progression rather than pure random chance.

Possible unlock methods:

- Meeting a character
- Reaching a relationship milestone
- Completing a side story
- Resolving a faction conflict
- Winning a match against that character
- Discovering an optional memory
- Completing a group event
- Promoting a woman within the harem
- Defeating a faction champion
- Unlocking an alternate story outcome

### Random rewards

Random packs may be used for minor characters, alternate artwork, card borders, foil or animated variants, voice lines, cosmetic card backs, and nonessential alternate versions.

Core relationship cards and Harem Queens should never depend entirely on randomized drops.

### Duplicate cards

Duplicate cards become **Memory Shards**.

Memory Shards may unlock:

- Alternate artwork
- Animated card versions
- Additional voice lines
- Foil borders
- Character gallery entries
- Cosmetic deck themes
- Small side-grade variants

Duplicates should not provide unlimited numerical upgrades.

---

## 16. Visual Novel Integration

The mini-game should react to the player's relationships and story choices.

Possible integrations include:

- A woman comments when the player adds her card to a deck
- A woman reacts when she becomes Harem Queen
- A former Harem Queen responds to being replaced
- Rival characters comment when placed in the same deck
- Friends gain special Reunion dialogue
- A character reacts when her card wins a round
- Alternate artwork unlocks after major relationship scenes
- Faction leaders challenge the player with themed decks
- Card victories unlock optional conversations, dates, outfits, information, or resources
- The player's current Harem Queen changes menu presentation and card-table dialogue
- Certain deck combinations reveal lore about relationships between characters
- A character's card ability evolves after her personal arc

The card game may provide alternate solutions to optional story problems, but it should not permanently block the main narrative.

---

## 17. Opponent Design

Opponents should use decks that express their personalities and narrative roles.

### Casual opponents

- Straightforward cards
- One visible strategy
- Few disruptive effects
- Forgiving passing behavior

### Skilled opponents

- Strong faction synergy
- Better timing
- Strategic passing
- A small number of disruptive cards

### Faction champions

- Highly focused faction decks
- Unique Leader variants
- Signature Legendary cards
- Clear mechanical identity

### Boss opponents

Bosses may bend one normal rule, such as:

- Starting with a Persistent card
- Using a unique Harem Queen equivalent
- Gaining a faction-wide passive effect
- Having six turns in one specific round
- Transforming one card after losing a round

Boss rule-breaking should be clearly explained before the match.

---

## 18. Match-Length Controls

To keep matches short:

- Seven-card opening hand
- One additional draw before rounds two and three
- Two rows only
- Five turns per player per round
- One card played per turn
- No one-use Plot cards
- No mana or resource calculations during play
- No direct attacks or health totals
- No manual response windows
- Fast, skippable animations
- Automatic effect resolution
- Optional turn timer of approximately 20 seconds
- Automatic round resolution at the turn limit

Expected match duration:

- Easy match: 3–4 minutes
- Normal match: 4–6 minutes
- Close three-round match: 6–8 minutes

---

## 19. User Interface Requirements

Every card should communicate its role at a glance.

The interface should clearly show:

- Strength in a large number
- Personality icon
- Faction crest
- Rarity frame
- Preferred row
- Active perks
- Disabled status
- Protected or Immune status
- Strength changes
- Harem Queen and Leader effects
- Current round score
- Cards remaining in hand
- Whether an opponent has passed

### Tooltip rules

Hovering over or selecting a card should explain:

- Its complete ability
- Its Personality
- Its Faction
- Its current Strength calculation
- Any active protection or immunity
- The source of each current bonus or penalty

Keywords should always have short tooltips.

---

## 20. Prototype Scope

The first playable prototype should contain:

- 1 Leader
- 3 Harem Queens
- 36 Character cards
- 6 cards from each Faction
- At least 6 cards from each Personality
- 6 premade decks
- 3 opponent difficulty levels
- 1 tutorial match
- 1 faction champion
- Basic deck construction
- Card acquisition through test rewards

### Prototype abilities

The first prototype should initially test only:

- Bond
- Rivalry
- Devotion
- Protected
- Immune
- Command
- Intimidate
- Disrupt
- Move
- Persistent

More mechanics should be introduced only after the base match loop is proven enjoyable.

---

## 21. Balance Principles

The balance target is not perfect equality between every individual card. The target is for every Faction, Personality, Harem Queen, and major deck archetype to have meaningful advantages and weaknesses.

Key principles:

- High Strength should reduce ability power or increase Prestige
- Strong disruption should appear on lower-Strength cards
- Row-wide effects should use small values
- Permanent immunity should be narrow
- Harem Queen abilities should encourage strategies rather than provide free victory
- Persistent cards should lose value or begin with lower Strength
- Resurgence effects should have strict limitations
- No infinite loops
- No card should be mandatory in every competitive deck
- Common cards should remain useful in optimized decks
- Story-favorite characters should have viable cards at several rarities

---

## 22. Recommended Core Direction

The strongest central identity is:

> **The Leader defines how the protagonist plays, the Harem Queen defines what the harem values, Personalities define how characters behave, and Factions define how they organize power.**

This creates four clear layers:

1. **Leader:** The player's overall tactical style
2. **Harem Queen:** The deck's central relationship and hierarchy
3. **Personality:** Individual behavioral synergy
4. **Faction:** Political, cultural, or social allegiance

A Charmer Leader with a Leonis Heart Harem Queen should feel different from the same Leader with a Sanctum Moon Harem Queen.

Likewise, two cards may share a Faction while behaving very differently because of their Personalities.

This structure supports collection, narrative progression, deck experimentation, and character identity without exceeding the intended complexity level.
