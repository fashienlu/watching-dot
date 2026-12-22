import {test} from 'node:test'
import assert from 'node:assert/strict'
import {serviceMetric} from './service-resources.ts'
test('only uses the current sample for the specific service, including measured zero',()=>{
 const p={at:100000,processes:{'obs-desktop:main':{cpu:0,gpu:0},'obs-desktop:mux1':{cpu:22,gpu:0},'total:main':{cpu:61}}}
 assert.equal(serviceMetric(p,'cpu','obs-desktop',100000),22)
 assert.equal(serviceMetric(p,'gpu','obs-desktop',100000),0)
 assert.equal(serviceMetric(p,'cpu','receiver',100000),undefined)
 assert.equal(serviceMetric(p,'cpu','obs-desktop',131000),undefined)
 assert.equal(serviceMetric(p,'cpu','obs-desktop',94000),undefined)
})