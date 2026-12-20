import React from 'react';
import {NativeModules, Text, TextInput, FlatList} from 'react-native';
import Renderer from 'react-test-renderer';
import QaApp from '../QaApp';
jest.mock('react-native-safe-area-context',()=>{
 const {View}=require('react-native');
 return {SafeAreaProvider:View,SafeAreaView:View};
});
test('isolated QA starts in synthetic chat and never uses production ports',async()=>{
 const trap=jest.fn(()=>{throw Error('production port')});
 const ports=new Proxy({},{get:()=>trap});
 NativeModules.WdNativeStatus=ports;
 NativeModules.WdTransfer=ports;
 let tree!:Renderer.ReactTestRenderer;
 await Renderer.act(async()=>{tree=Renderer.create(<QaApp/>)});
 const text=()=>tree.root.findAllByType(Text).map(t=>t.props.children).join(' ');
 const press=async(label:string)=>{
  const btn=tree.root.findAll(n=>n.props.accessibilityRole==='button'&&typeof n.props.onPress==='function')
    .find(n=>n.findAllByType(Text).some(t=>t.props.children===label));
  expect(btn).toBeDefined();
  expect(btn!.props.disabled).not.toBe(true);
  await Renderer.act(async()=>{btn!.props.onPress()});
 };
 expect(text()).toContain('QA · 离线对话');
 expect(tree.root.findByType(FlatList).props.data).toHaveLength(48);
 await press('刷新');
 await Renderer.act(async()=>tree.root.findByType(TextInput).props.onChangeText('QA local sample'));
 await press('本机预览');
 expect(tree.root.findByType(FlatList).props.data[0].label).toBe('QA local sample');
 expect(text()).toContain('仅在本机预览，未发送');
 await press('设置');
 expect(text()).toContain('不监听通知');
 await press('返回聊天');
 expect(text()).toContain('QA · 离线对话');
 expect(trap).not.toHaveBeenCalled();
 await Renderer.act(async()=>tree.unmount());
});
