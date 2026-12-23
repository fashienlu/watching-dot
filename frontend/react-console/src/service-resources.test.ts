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
test('native monitor accounts for the distinct Big gateway and relay without inventing a missing process',()=>{
 const p={at:100000,processes:{'obs-camera:main':{cpu:1.5,memMiB:10,gpu:0},'relay:main':{cpu:0.5,memMiB:20,gpu:2}}}
 assert.equal(serviceMetric(p,'cpu','obs-camera',100000),2)
 assert.equal(serviceMetric(p,'memMiB','obs-camera',100000),30)
 assert.equal(serviceMetric(p,'gpu','obs-camera',100000),2)
 assert.equal(serviceMetric({...p,processes:{'relay:main':{cpu:0.5}}},'cpu','obs-camera',100000),undefined)
})