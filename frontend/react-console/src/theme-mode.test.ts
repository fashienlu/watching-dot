import {test} from 'node:test'
import assert from 'node:assert/strict'
import {asThemeMode,themeIsDark} from './theme-mode.ts'
test('system light/dark follows OS; explicit choice overrides it; invalid persisted value defaults system',()=>{
 assert.equal(asThemeMode('bad'),'system')
 assert.equal(asThemeMode('light'),'light')
 assert.equal(themeIsDark('light',true),false)
 assert.equal(themeIsDark('dark',false),true)
 assert.equal(themeIsDark('system',true),true)
 assert.equal(themeIsDark('system',false),false)
})

test('OLED stays dark independent of system',()=>assert.equal(themeIsDark(asThemeMode('oled'),false),true))
